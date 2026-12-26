//! Read and change another device's Resources, as typed Rust values.
//!
//! The [`Initiator`] here is the device that asks. It checks each request against the list of
//! Resources the other device (the *Responder*) published, before sending it (M2-103 §3.2, §8 to
//! §11, §14).
//!
//! Each answer is reported as an [`Event`]. See the [crate page](crate#quick-start) for a whole
//! conversation.
//!
//! It sends nothing and reads no clock: you carry its messages and pass it the time.
//!
//! # Examples
//!
//! Each inquiry has its own number, which the matching event repeats:
//!
//! ```
//! # use tutti_midi_ci::Muid;
//! # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! # use tutti_midi_ci::message::{Decoded, Message};
//! # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
//! # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
//! # use tutti_midi_ci_pe::encoding::BodyLimit;
//! # use tutti_midi_ci_pe::property::Data;
//! # use tutti_midi_ci_pe::resource::{Defined, resource_list};
//! # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
//! # use tutti_ump::Instant;
//! # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
//! # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
//! # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
//! # let reassembly = ReassemblyLimits {
//! #     streams: MessageLimit::new(8).unwrap(),
//! #     bytes: BufferLimit::new(1 << 16).unwrap(),
//! # };
//! # let body_limit = BodyLimit::new(1 << 16).unwrap();
//! # let settings = transaction::Settings {
//! #     capabilities,
//! #     receivable_maximum_sysex_message_size: size,
//! #     reassembly,
//! #     body_limit,
//! # };
//! # let now = Instant::from_micros(0);
//! # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
//! # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
//! # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
//! # let mut store = Store::new(device_info);
//! # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
//! # store.declare(entry.build().unwrap()).unwrap();
//! # store.put(None, Data::LocalOn(true)).unwrap();
//! # let mut synth = Responder::new(
//! #     synth_muid,
//! #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
//! # );
//! # synth.add_peer(keyboard_muid, size);
//! # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
//! # fn talk(
//! #     keyboard: &mut Initiator,
//! #     synth: &mut Responder,
//! #     store: &mut Store,
//! #     mut asks: Vec<initiator::Action>,
//! #     mut tells: Vec<responder::Action>,
//! # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
//! #     let now = Instant::from_micros(0);
//! #     let (mut heard, mut done) = (Vec::new(), Vec::new());
//! #     while !asks.is_empty() || !tells.is_empty() {
//! #         for action in std::mem::take(&mut asks) {
//! #             match action {
//! #                 initiator::Action::Send(m) => {
//! #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
//! #                 }
//! #                 initiator::Action::Event(e) => heard.push(*e),
//! #                 _ => {}
//! #             }
//! #         }
//! #         for action in std::mem::take(&mut tells) {
//! #             match action {
//! #                 responder::Action::Send(m) => {
//! #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
//! #                 }
//! #                 responder::Action::Event(e) => done.push(e),
//! #                 _ => {}
//! #             }
//! #         }
//! #     }
//! #     (heard, done)
//! # }
//! # let mut out = Vec::new();
//! # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
//! # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
//! # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
//! let mut out = Vec::new();
//! let first = keyboard.get(&inquiry::Get::new(local_on.clone()), now, &mut out).unwrap();
//! let second = keyboard.get(&inquiry::Get::new(local_on), now, &mut out).unwrap();
//! assert!(second.get() > first.get());
//! ```

use crate::inquiry;
use crate::resource;
use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::num::NonZeroU32;
use tutti_ump::Instant;

use crate::cache::{self, Cached, GetCache};
use crate::chunk::FlowControl;
use crate::encoding::Mutual;
use crate::property;
use crate::transaction::{self, TransactionError};

use crate::header::Change;
use crate::header::PartialUpdate;
use crate::header::{self, JsonError};
use crate::header::{MediaType, SubscribeId};
use crate::inquiry::{SetBody, judging_entry};
use crate::resource::Defined;
use crate::resource::resource_list;
use crate::resource::state::StateStamp;
use crate::status;
use tutti_midi_ci::Action as CiAction;
use tutti_midi_ci::Muid;
use tutti_midi_ci::management;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::message::Decoded;
use tutti_midi_ci::property_exchange::Capabilities;
use tutti_midi_ci::property_exchange::RequestId;

mod calls;
mod completion;

/// The most entries [`get_list`](Initiator::get_list) collects, 65 536.
///
/// A device that never ends its list therefore cannot make it grow without bound.
pub const MAX_LIST_ENTRIES: usize = 1 << 16;

/// The number of one inquiry, repeated in the event that ends it.
///
/// It is not the Request ID of the spec, which is reused after a request ends (M2-103 §5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InquiryId(u64);

impl InquiryId {
    /// Returns the number.
    ///
    /// See [`Event`](Event#examples) for an example.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Why an [`Initiator`] refused to make an inquiry (M2-103 §8).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum InquiryError {
    /// It breaks a rule of the Resource, or of the device's entry for it.
    #[error(transparent)]
    Refused(#[from] inquiry::RefusedError),
    /// The request cannot be started.
    #[error(transparent)]
    Exchange(#[from] transaction::Error),
    /// No such Subscription is active.
    #[error("no subscription {0}")]
    NoSubscription(SubscribeId),
}

/// Why a list sent in pages could not be put together (M2-103 §8.6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum PaginationError {
    /// A reply to a paged Get lacks `totalCount`, which the spec requires (M2-103 §8.6.2).
    #[error("the reply has no totalCount")]
    NoTotalCount,
    /// A page had no entries, though fewer than `totalCount` had arrived.
    #[error("a page is empty with {have} of {total} entries")]
    EmptyPage {
        /// How many entries have arrived.
        have: usize,
        /// The `totalCount`.
        total: u32,
    },
    /// The list is longer than [`MAX_LIST_ENTRIES`].
    #[error("the list is longer than {MAX_LIST_ENTRIES} entries")]
    TooLong,
}

/// Why an inquiry did not end in the data wanted (M2-103 §8).
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The request did not end in a successful reply; a failed reply's status and message are
    /// inside.
    #[error("the transaction did not end in a reply of success: {0:?}")]
    Peer(Box<TransactionError>),
    /// The body is not JSON.
    #[error(transparent)]
    Json(#[from] JsonError),
    /// The body is not valid data for that Resource.
    #[error(transparent)]
    Data(#[from] property::Error),
    /// The pages of a list do not make a list.
    #[error(transparent)]
    Pagination(#[from] PaginationError),
    /// A follow-up request the inquiry needed could not be started.
    #[error(transparent)]
    Exchange(#[from] transaction::Error),
}

/// How the data of a Subscription came to change (M2-103 §11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UpdateKind {
    /// The first read, after the Subscription started.
    Initial,
    /// A `full` update replaced the data.
    Full,
    /// A `partial` update changed part of it.
    Partial,
    /// It was read again, after a `notify` or an update that could not be used (M2-103 §11.2).
    Refreshed,
}

/// What the [`Initiator`] tells your program happened (M2-103 §8).
///
/// # Examples
///
/// Matching the event that ends a read:
///
/// ```
/// # use tutti_midi_ci::Muid;
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # use tutti_midi_ci::message::{Decoded, Message};
/// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
/// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
/// # use tutti_midi_ci_pe::encoding::BodyLimit;
/// # use tutti_midi_ci_pe::property::Data;
/// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
/// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
/// # use tutti_ump::Instant;
/// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
/// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
/// # let reassembly = ReassemblyLimits {
/// #     streams: MessageLimit::new(8).unwrap(),
/// #     bytes: BufferLimit::new(1 << 16).unwrap(),
/// # };
/// # let body_limit = BodyLimit::new(1 << 16).unwrap();
/// # let settings = transaction::Settings {
/// #     capabilities,
/// #     receivable_maximum_sysex_message_size: size,
/// #     reassembly,
/// #     body_limit,
/// # };
/// # let now = Instant::from_micros(0);
/// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
/// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
/// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
/// # let mut store = Store::new(device_info);
/// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
/// # store.declare(entry.build().unwrap()).unwrap();
/// # store.put(None, Data::LocalOn(true)).unwrap();
/// # let mut synth = Responder::new(
/// #     synth_muid,
/// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
/// # );
/// # synth.add_peer(keyboard_muid, size);
/// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
/// # fn talk(
/// #     keyboard: &mut Initiator,
/// #     synth: &mut Responder,
/// #     store: &mut Store,
/// #     mut asks: Vec<initiator::Action>,
/// #     mut tells: Vec<responder::Action>,
/// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
/// #     let now = Instant::from_micros(0);
/// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
/// #     while !asks.is_empty() || !tells.is_empty() {
/// #         for action in std::mem::take(&mut asks) {
/// #             match action {
/// #                 initiator::Action::Send(m) => {
/// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
/// #                 }
/// #                 initiator::Action::Event(e) => heard.push(*e),
/// #                 _ => {}
/// #             }
/// #         }
/// #         for action in std::mem::take(&mut tells) {
/// #             match action {
/// #                 responder::Action::Send(m) => {
/// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
/// #                 }
/// #                 responder::Action::Event(e) => done.push(e),
/// #                 _ => {}
/// #             }
/// #         }
/// #     }
/// #     (heard, done)
/// # }
/// # let mut out = Vec::new();
/// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
/// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
/// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
/// let mut out = Vec::new();
/// let asked = keyboard.get(&inquiry::Get::new(local_on), now, &mut out).unwrap();
/// let (heard, _) = talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
/// for event in heard {
///     if let initiator::Event::Get { inquiry, result, .. } = event {
///         assert_eq!(inquiry, asked);
///         assert_eq!(inquiry.get(), asked.get());
///         assert_eq!(result.unwrap(), Data::LocalOn(true));
///     }
/// }
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// The device said what it can do, and its list of Resources is being read.
    Capabilities(Capabilities),
    /// The device did not say what it can do.
    CapabilitiesFailed(management::InquiryError),
    /// The list of Resources arrived; inquiries are checked against it from now on.
    ResourceList(resource_list::List),
    /// The list of Resources could not be read.
    ResourceListFailed(Error),
    /// A read, of one Resource or of a whole list, ended.
    Get {
        /// The inquiry's number.
        inquiry: InquiryId,
        /// What was asked for.
        target: inquiry::Target,
        /// The data, or why not.
        result: Result<property::Data, Error>,
    },
    /// A change ended.
    Set {
        /// The inquiry's number.
        inquiry: InquiryId,
        /// The Resource that was changed.
        resource: resource::Resource,
        /// The status of the reply, 200 or 201, or why not.
        result: Result<status::Code, Error>,
        /// Text the device sent for the user to read, as after an action (M2-103 §13.1.1).
        message: Option<header::Message>,
        /// The new revision and time of an accepted State, as the device gave them (M2-111 §3.3).
        ///
        /// `None` for other Resources and for a failed change.
        stamp: Option<StateStamp>,
    },
    /// A Subscription started, and the Resource is being read.
    Subscribed {
        /// The inquiry's number.
        inquiry: InquiryId,
        /// Which Subscription.
        subscribe_id: SubscribeId,
        /// The Resource it is to.
        target: inquiry::Target,
    },
    /// A Subscription did not start.
    SubscribeFailed {
        /// The inquiry's number.
        inquiry: InquiryId,
        /// The Resource asked for.
        target: inquiry::Target,
        /// Why it failed.
        failure: Error,
    },
    /// This side ended a Subscription.
    Unsubscribed {
        /// The inquiry's number.
        inquiry: InquiryId,
        /// Which Subscription.
        subscribe_id: SubscribeId,
        /// The device's reply, or why none came. The Subscription is over either way.
        result: Result<status::Code, Error>,
    },
    /// The data of a Subscription changed.
    Updated {
        /// Which Subscription.
        subscribe_id: SubscribeId,
        /// The Resource it is to.
        target: inquiry::Target,
        /// The data as it now is.
        data: property::Data,
        /// What changed it.
        how: UpdateKind,
    },
    /// An update could not be used and the re-read failed, so the data kept is out of date.
    SyncFailed {
        /// Which Subscription.
        subscribe_id: SubscribeId,
        /// Why the data could not be read.
        failure: Error,
    },
    /// The other device ended a Subscription.
    SubscriptionEnded {
        /// Which Subscription.
        subscribe_id: SubscribeId,
        /// The Resource it is to.
        target: inquiry::Target,
    },
}

/// What the [`Initiator`] wants done next: send a message, or look at an event (M2-103 §5.1).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Action {
    /// Send this message to the other device.
    Send(ci_message::Message),
    /// Something happened.
    Event(Box<Event>),
}

fn event(event: Event) -> Action {
    Action::Event(Box::new(event))
}

#[derive(Debug)]
struct Walk {
    inquiry: InquiryId,
    target: inquiry::Target,
    encoding: Mutual,
    size: NonZeroU32,
    pages: Vec<header::Json>,
    have: usize,
    /// The page the request in flight asks for.
    requested: header::Page,
    /// The cache's drop count when that request started.
    drops: u64,
}

/// What a page did to a walk.
enum Stepped {
    /// The walk needs the next page.
    More,
    /// The walk is over, with its list or its failure.
    Ended(Result<property::Data, Error>),
}

impl Walk {
    /// The page after the entries kept.
    fn next_page(&self) -> header::Page {
        header::Page {
            offset: u32::try_from(self.have).unwrap_or(u32::MAX),
            limit: self.size,
        }
    }

    /// Takes a page of the walk, with the `totalCount` of its reply.
    fn step(&mut self, step: Result<(header::Json, u32), Error>) -> Stepped {
        let (page, total) = match step {
            Ok(step) => step,
            Err(failure) => return Stepped::Ended(Err(failure)),
        };
        let items = page.as_array().map_or(0, <[header::Json]>::len);
        self.have += items;
        self.pages.push(page);
        let have = u32::try_from(self.have).unwrap_or(u32::MAX);
        if self.have > MAX_LIST_ENTRIES {
            return Stepped::Ended(Err(PaginationError::TooLong.into()));
        }
        if have >= total {
            let joined = property::Data::decode_pages(self.target.resource(), &self.pages)
                .map_err(Error::from);
            return Stepped::Ended(joined);
        }
        if items == 0 {
            let fault = PaginationError::EmptyPage {
                have: self.have,
                total,
            };
            return Stepped::Ended(Err(fault.into()));
        }
        Stepped::More
    }
}

#[derive(Debug)]
enum Operation {
    List,
    Get {
        inquiry: InquiryId,
        target: inquiry::Target,
        page: Option<header::Page>,
        /// The cache's drop count when the Get started.
        drops: u64,
    },
    Walk(Walk),
    Set {
        inquiry: InquiryId,
        target: inquiry::Target,
    },
    Subscribe {
        inquiry: InquiryId,
        target: inquiry::Target,
    },
    Unsubscribe {
        inquiry: InquiryId,
        subscribe_id: SubscribeId,
    },
    Sync {
        subscribe_id: SubscribeId,
        how: UpdateKind,
    },
}

#[derive(Debug)]
struct Sub {
    id: SubscribeId,
    target: inquiry::Target,
    data: Option<property::Data>,
}

/// Reads and changes the Resources of one other device.
///
/// The device that asks is the *Initiator*. A *Resource* is one named thing that can be read or
/// set, such as whether local control is on.
///
/// It reports results as [`Event`]s, typed. Use [`transaction::Initiator`] instead for raw bytes.
///
/// # Examples
///
/// `talk` carries messages between the two devices, as in the crate's quick start:
///
/// ```
/// # use tutti_midi_ci::Muid;
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # use tutti_midi_ci::message::{Decoded, Message};
/// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
/// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
/// # use tutti_midi_ci_pe::encoding::BodyLimit;
/// # use tutti_midi_ci_pe::property::Data;
/// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
/// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
/// # use tutti_ump::Instant;
/// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
/// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
/// # let reassembly = ReassemblyLimits {
/// #     streams: MessageLimit::new(8).unwrap(),
/// #     bytes: BufferLimit::new(1 << 16).unwrap(),
/// # };
/// # let body_limit = BodyLimit::new(1 << 16).unwrap();
/// # let settings = transaction::Settings {
/// #     capabilities,
/// #     receivable_maximum_sysex_message_size: size,
/// #     reassembly,
/// #     body_limit,
/// # };
/// # let now = Instant::from_micros(0);
/// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
/// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
/// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
/// # let mut store = Store::new(device_info);
/// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
/// # store.declare(entry.build().unwrap()).unwrap();
/// # store.put(None, Data::LocalOn(true)).unwrap();
/// # let mut synth = Responder::new(
/// #     synth_muid,
/// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
/// # );
/// # synth.add_peer(keyboard_muid, size);
/// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
/// # fn talk(
/// #     keyboard: &mut Initiator,
/// #     synth: &mut Responder,
/// #     store: &mut Store,
/// #     mut asks: Vec<initiator::Action>,
/// #     mut tells: Vec<responder::Action>,
/// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
/// #     let now = Instant::from_micros(0);
/// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
/// #     while !asks.is_empty() || !tells.is_empty() {
/// #         for action in std::mem::take(&mut asks) {
/// #             match action {
/// #                 initiator::Action::Send(m) => {
/// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
/// #                 }
/// #                 initiator::Action::Event(e) => heard.push(*e),
/// #                 _ => {}
/// #             }
/// #         }
/// #         for action in std::mem::take(&mut tells) {
/// #             match action {
/// #                 responder::Action::Send(m) => {
/// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
/// #                 }
/// #                 responder::Action::Event(e) => done.push(e),
/// #                 _ => {}
/// #             }
/// #         }
/// #     }
/// #     (heard, done)
/// # }
/// # let mut out = Vec::new();
/// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
/// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
/// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
/// let mut out = Vec::new();
/// keyboard.get(&inquiry::Get::new(local_on), now, &mut out).unwrap();
/// let (heard, _) = talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
/// assert!(matches!(
///     &heard[..],
///     [initiator::Event::Get { result: Ok(Data::LocalOn(true)), .. }]
/// ));
/// ```
///
/// # The list of Resources
///
/// After the device says what it can do, its list of Resources is read on its own (M2-103 §3.2).
/// Every inquiry is then checked against the entry there.
///
/// The check covers reading, changing, partial changes, subscribing, `resId`, paging, encoding and
/// Flow Control. Before the list arrives only the rules of the Resource itself apply.
///
/// # Long lists
///
/// [`get_list`](Self::get_list) reads a list the device sends in pages, page by page, to the end.
///
/// # Subscriptions
///
/// [`subscribe`](Self::subscribe) keeps the data current for you. It reads the Resource once, then
/// applies each update.
///
/// It reads again after a `notify`, or after an update it cannot use (M2-103 §11.2). Every change
/// is an [`Event::Updated`].
#[derive(Debug)]
pub struct Initiator {
    transactions: transaction::Initiator,
    list: Option<resource_list::List>,
    operations: Vec<(RequestId, Operation)>,
    /// The typed target and the data of each Subscription the transaction layer
    /// answers for: opened and ended at the same events as its table of Ids.
    subs: Vec<Sub>,
    cache: GetCache,
    next_call: u64,
    /// The transaction layer's actions of one inquiry, kept to reuse its room.
    queue: VecDeque<CiAction<transaction::Event>>,
}

impl Initiator {
    /// Creates an initiator for the device with MUID `peer`, speaking as MUID `own`.
    ///
    /// The first message to send, which asks what the device can do, is added to `out`. `now` is
    /// the current time.
    ///
    /// See the [crate quick start](crate#quick-start) for the loop that follows.
    pub fn new(
        own: Muid,
        peer: Muid,
        settings: transaction::Settings,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Self {
        let mut queue = VecDeque::new();
        let transactions = transaction::Initiator::new(own, peer, settings, now, &mut queue);
        let mut this = Self {
            transactions,
            queue: VecDeque::new(),
            list: None,
            operations: Vec::new(),
            subs: Vec::new(),
            cache: GetCache::default(),
            next_call: 0,
        };
        this.map(&mut queue, now, out);
        this
    }

    /// Chooses whether cached replies of one Resource expire separately or together.
    ///
    /// The default is [`cache::Scope::PerRequest`] (M2-103 §7.4.3). Call it just after
    /// [`new`](Self::new).
    ///
    /// # Examples
    ///
    /// Keeping the pages of one Resource together:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// use tutti_midi_ci_pe::cache::Scope;
    ///
    /// let mut out = Vec::new();
    /// let grouped = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out)
    ///     .cache_scope(Scope::PerResource);
    /// assert!(grouped.resource_list().is_none());
    /// ```
    #[must_use]
    pub fn cache_scope(mut self, scope: cache::Scope) -> Self {
        self.cache.set_scope(scope);
        self
    }

    /// Returns the device's list of Resources, or `None` before it arrives.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let list = keyboard.resource_list().unwrap();
    /// assert!(list.entry(&Defined::LocalOn).is_some());
    /// assert!(list.entry(&Defined::ChannelList).is_none());
    /// ```
    #[must_use]
    pub fn resource_list(&self) -> Option<&resource_list::List> {
        self.list.as_ref()
    }

    /// Returns the lower layer, for looking at the requests in progress.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let mut out = Vec::new();
    /// keyboard.get(&inquiry::Get::new(local_on), now, &mut out).unwrap();
    /// assert_eq!(keyboard.transactions().in_flight(), 1);
    /// ```
    #[must_use]
    pub fn transactions(&self) -> &transaction::Initiator {
        &self.transactions
    }

    /// Returns each active Subscription, its Resource and the data kept, if any yet.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let mut out = Vec::new();
    /// keyboard.subscribe(&inquiry::Get::new(local_on), now, &mut out).unwrap();
    /// talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    ///
    /// let (_, target, data) = keyboard.subscriptions().next().unwrap();
    /// assert_eq!(target.resource(), &Defined::LocalOn);
    /// assert_eq!(data, Some(&Data::LocalOn(true)));
    /// ```
    pub fn subscriptions(
        &self,
    ) -> impl Iterator<Item = (&SubscribeId, &inquiry::Target, Option<&property::Data>)> {
        self.subs
            .iter()
            .map(|s| (&s.id, &s.target, s.data.as_ref()))
    }

    /// Asks again what the device can do; then its list of Resources is read again.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let mut out = Vec::new();
    /// keyboard.inquire_capabilities(now, &mut out);
    /// let (heard, _) = talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// assert!(heard.iter().any(|e| matches!(e, initiator::Event::ResourceList(_))));
    /// ```
    pub fn inquire_capabilities(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        self.run_transaction(now, out, transaction::Initiator::inquire_capabilities);
    }

    /// Runs `inquiry` on the transaction layer and maps what it made, through the queue kept to
    /// reuse its room.
    fn run_transaction<R>(
        &mut self,
        now: Instant,
        out: &mut impl Extend<Action>,
        inquiry: impl FnOnce(
            &mut transaction::Initiator,
            Instant,
            &mut VecDeque<CiAction<transaction::Event>>,
        ) -> R,
    ) -> R {
        let mut queue = core::mem::take(&mut self.queue);
        let result = inquiry(&mut self.transactions, now, &mut queue);
        self.map(&mut queue, now, out);
        self.queue = queue;
        result
    }

    fn inquiry_id(&mut self) -> InquiryId {
        let id = InquiryId(self.next_call);
        self.next_call += 1;
        id
    }

    /// The entry that judges an inquiry for `resource`: the list's, when the list
    /// is known, and ResourceList's own always.
    fn entry(
        &self,
        resource: &resource::Resource,
    ) -> Result<Option<Cow<'_, resource_list::Entry>>, inquiry::RefusedError> {
        match &self.list {
            None if *resource != Defined::ResourceList => Ok(None),
            list => {
                judging_entry(list.as_ref().and_then(|l| l.entry(resource)), resource).map(Some)
            }
        }
    }
}

impl From<&inquiry::Get> for transaction::Get {
    fn from(get: &inquiry::Get) -> Self {
        Self {
            resource: get.target().resource().into(),
            res_id: get.target().res_id().cloned(),
            page: get.page(),
            mutual_encoding: get.encoding(),
            flow_control: get.flow_control(),
            body_limit: get.body_limit(),
        }
    }
}

fn parse(response: &transaction::Reply) -> Result<header::Json, Error> {
    Ok(header::Json::try_from(response.body.as_slice())?)
}

/// The data of a reply: JSON, or the bytes of its media type.
fn decode(
    resource: impl Into<resource::Resource>,
    response: &transaction::Reply,
) -> Result<property::Data, Error> {
    let data = match response.header.media_type.as_ref() {
        Some(media_type) => {
            property::Data::decode_bytes(resource, Some(media_type), &response.body)?
        }
        None => property::Data::decode(resource, &parse(response)?)?,
    };
    match data {
        property::Data::State(state) => Ok(property::Data::State(
            state.read_header(&response.header.extra)?,
        )),
        other => Ok(other),
    }
}

fn read_full(
    resource: &resource::Resource,
    media_type: Option<&MediaType>,
    bytes: &[u8],
) -> Option<property::Data> {
    property::Data::decode_bytes(resource, media_type, bytes).ok()
}

/// The data with the changes of a `partial` update made, when they can be.
fn apply_partial(kept: &property::Data, bytes: &[u8]) -> Option<property::Data> {
    let update = PartialUpdate::try_from(&header::Json::try_from(bytes).ok()?).ok()?;
    let changed = update.apply(&kept.to_json().ok()?).ok()?;
    property::Data::decode(kept.resource(), &changed).ok()
}

impl Initiator {
    /// Returns when [`on_timeout`](Self::on_timeout) must next be called, or `None` if nothing
    /// waits.
    ///
    /// The time is measured from the same origin as the `now` you pass in.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// assert_eq!(keyboard.deadline(), None);
    /// let mut out = Vec::new();
    /// keyboard.get(&inquiry::Get::new(local_on), now, &mut out).unwrap();
    /// assert_eq!(keyboard.deadline(), Some(Instant::from_micros(3_000_000)));
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.transactions.deadline()
    }

    /// Handles one MIDI-CI message received from the device.
    ///
    /// Messages from other devices are ignored. What to do next is added to `out`.
    ///
    /// See the [type example](Initiator#examples), where `talk` feeds it.
    pub fn on_message(&mut self, decoded: &Decoded, now: Instant, out: &mut impl Extend<Action>) {
        self.run_transaction(now, out, |pe, now, queue| {
            pe.on_message(decoded, now, queue)
        });
    }

    /// Ends every request that has waited too long, given the current time.
    ///
    /// Call it when [`deadline`](Self::deadline) is reached. Calling it early does nothing.
    ///
    /// # Examples
    ///
    /// A request that gets no answer fails after three seconds:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let mut out = Vec::new();
    /// keyboard.get(&inquiry::Get::new(local_on), now, &mut out).unwrap();
    ///
    /// let mut late = Vec::new();
    /// keyboard.on_timeout(Instant::from_micros(3_000_000), &mut late);
    /// assert!(late.iter().any(|a| matches!(
    ///     a,
    ///     initiator::Action::Event(e) if matches!(**e, initiator::Event::Get { result: Err(_), .. })
    /// )));
    /// ```
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        self.run_transaction(now, out, transaction::Initiator::on_timeout);
    }
}

#[cfg(test)]
mod tests;
