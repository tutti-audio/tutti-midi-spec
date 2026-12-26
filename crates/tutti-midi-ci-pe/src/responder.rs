//! Answer another device's questions about your Resources.
//!
//! The [`Responder`] here is the device that answers. It answers from a [`store::Store`]
//! (M2-103 §5 to §12, §14, §15), and tells devices that subscribed when it changes.
//!
//! It sends nothing and reads no clock: you carry its messages and pass it the time.

use crate::resource;
use crate::resource::resource_list;
use crate::store;
use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use tutti_midi_ci::management;
use tutti_midi_ci::property_exchange;
use tutti_midi_ci::property_exchange::Role;

use tutti_midi_ci::timeout::has_passed;
use tutti_ump::Instant;

use tutti_units::Losses;

use crate::chunk::Key;
use crate::chunk::split_message;
use crate::chunk::{self, FlowControl, Reassembler, ReassemblyLimits};
use crate::encoding::Mutual;
use crate::encoding::{BodyLimit, decode_body, encode_body};
use crate::property;

use crate::header::SubscribeId;
use crate::header::{self, Change};
use crate::header::{JsonPointer, PartialError, PartialUpdate};
use crate::inquiry::SetHeader;
use crate::inquiry::judging_entry;
use crate::inquiry::link_target;
use crate::resource::Defined;

use crate::resource::state::{self, Arrival, RefusedAt, StateCheck, StateDevice, StateId};
use crate::status;
use crate::status::{Signal, TIMEOUT};
use crate::transaction::MAX_RESENDS;

use tutti_midi_ci::Muid;
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::header::Destination;
use tutti_midi_ci::header::Header;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::message::Decoded;
use tutti_midi_ci::property_exchange::Capabilities;
use tutti_midi_ci::property_exchange::Chunk;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_ci::property_exchange::RequestId;
use tutti_midi_ci::property_exchange::RequestIds;
use tutti_midi_ci::property_exchange::SimultaneousRequests;
use tutti_midi_ci::timeout;

mod inquiries;
mod subscription;
mod transactions;

/// The most changes a queued `partial` update holds before it falls back to a `full`
/// of the data as it is.
const MAX_QUEUED_CHANGES: usize = 64;

/// The limits a [`Responder`] works within (M2-103 §5.1).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
/// use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
/// use tutti_midi_ci_pe::encoding::BodyLimit;
/// use tutti_midi_ci_pe::responder::Settings;
///
/// let settings = Settings {
///     capabilities: Capabilities::new(SimultaneousRequests::new(4).unwrap()),
///     reassembly: ReassemblyLimits {
///         streams: MessageLimit::new(8).unwrap(),
///         bytes: BufferLimit::new(1 << 16).unwrap(),
///     },
///     body_limit: BodyLimit::new(1 << 16).unwrap(),
///     max_subscriptions: 16,
/// };
/// assert_eq!(settings.max_subscriptions, 16);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Settings {
    /// How many requests of the other device's this one takes at once (M2-103 §5.3).
    pub capabilities: Capabilities,
    /// The most that requests may buffer while their pieces arrive.
    pub reassembly: ReassemblyLimits,
    /// The largest body accepted after decoding.
    pub body_limit: BodyLimit,
    /// The most Subscriptions kept at once. The spec sets no limit.
    ///
    /// A further one is refused with status 343 and counted by [`losses`](Responder::losses).
    pub max_subscriptions: usize,
}

/// What the [`Responder`] tells your program happened (M2-103 §10).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// Another device changed data, which the store now holds.
    Set {
        /// The other device.
        peer: Muid,
        /// The Resource.
        target: crate::inquiry::Target,
        /// Whether all of the data was replaced or part of it (a Partial Set).
        how: Change,
    },
    /// A Subscription started.
    Subscribed {
        /// The other device.
        peer: Muid,
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// The Resource.
        target: crate::inquiry::Target,
    },
    /// A Subscription ended.
    Unsubscribed {
        /// The other device.
        peer: Muid,
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// Which side ended it.
        ended_by: Role,
    },
    /// Your device refused a State another device was sending.
    StateRefused {
        /// The other device.
        peer: Muid,
        /// The state.
        state_id: StateId,
        /// Whether the transfer was stopped early or refused after all of it arrived.
        refused_at: RefusedAt,
    },
    /// A request for a busy Resource was kept, and the sender asked to wait (M2-103 §12.2.1).
    ///
    /// It is answered when you call [`end_timeout_wait`](Responder::end_timeout_wait).
    TimeoutWait {
        /// The other device.
        peer: Muid,
        /// The Resource.
        target: crate::inquiry::Target,
    },
}

impl Event {
    /// Returns the MUID of the device the event is about.
    #[must_use]
    pub const fn peer(&self) -> Muid {
        match self {
            Self::Set { peer, .. }
            | Self::Subscribed { peer, .. }
            | Self::Unsubscribed { peer, .. }
            | Self::StateRefused { peer, .. }
            | Self::TimeoutWait { peer, .. } => *peer,
        }
    }
}

/// What the [`Responder`] wants done next: send a message, or look at an event (M2-103 §5.1).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Action {
    /// Send this message to the other device.
    Send(ci_message::Message),
    /// Something happened.
    Event(Event),
}

/// Why new data could not be published to the store and its subscribers (M2-103 §11).
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum PublishError {
    /// The store refuses the data.
    #[error(transparent)]
    Store(#[from] store::Error),
    /// The data belongs to a different Resource than the one named.
    #[error("the data is of {data} and the target is {target}")]
    WrongResource {
        /// The Resource of the data.
        data: resource::Resource,
        /// The Resource named.
        target: resource::Resource,
    },
    /// The store holds no data to change.
    #[error("{0} has no data to change")]
    NoData(resource::Resource),
    /// The change cannot be made to the data.
    #[error(transparent)]
    Change(#[from] PartialError),
    /// The data is not JSON, or the changed data is not valid for the Resource.
    #[error(transparent)]
    Data(#[from] property::Error),
}

#[derive(Debug)]
struct Peer {
    muid: Muid,
    max_sysex: ReceivableMaximumSysExMessageSize,
    /// How many Subscription messages the peer takes at once.
    takes: SimultaneousRequests,
    /// The Request IDs of the Subscription messages sent and not yet replied to.
    ids: RequestIds,
}

#[derive(Debug)]
struct Answered {
    id: SubscribeId,
    peer: Muid,
    target: crate::inquiry::Target,
    encoding: Mutual,
}

/// A Subscription message sent and not yet replied to.
#[derive(Debug)]
struct Outgoing {
    peer: Muid,
    id: RequestId,
    sub: SubscribeId,
    wait: Option<Instant>,
}

/// What waits for a free Request ID of a peer: one item per Subscription, which
/// later changes fold into.
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    /// Changes the Initiator has not been told: `partial` when they are sent.
    Partial(PartialUpdate),
    /// The data as it is when the slot frees: `full`, or `notify` when it does not
    /// fit one chunk.
    Resync,
    /// The Subscription ended.
    End,
}

#[derive(Debug)]
struct Queued {
    peer: Muid,
    sub: SubscribeId,
    pending: Pending,
}

/// A reply under Flow Control, sent a chunk at a time (M2-103 §15.2).
#[derive(Debug)]
struct Stream {
    peer: Muid,
    id: RequestId,
    chunks: Vec<Chunk>,
    /// How many chunks have been sent: the last is the one waiting for its ACK.
    sent: usize,
    resends: u8,
    wait: Option<Instant>,
}

/// An inquiry kept while its Resource is busy.
#[derive(Debug)]
struct Deferred {
    received: chunk::DataSet,
    target: crate::inquiry::Target,
    wait: timeout::Wait,
    /// When to ask the Initiator for more time if the Resource is still busy;
    /// `None` when that time is one the clock cannot represent: never.
    renew: Option<Instant>,
}

enum Handled {
    Reply(header::Reply, Vec<u8>),
    /// A reply to send under Flow Control.
    Streamed(header::Reply, Vec<u8>),
    Defer(crate::inquiry::Target, timeout::Wait),
}

/// Writes the text a reply to a Set carries for the user to read (M2-103 §13.1.1).
///
/// Give one to [`Responder::reply_message`].
pub trait ReplyMessage: core::fmt::Debug + Send {
    /// Returns the text for the Set of `data` at `target`, or `None` for no text.
    ///
    /// It is called for a Set that will be answered as done.
    fn message(
        &mut self,
        target: &crate::inquiry::Target,
        data: &property::Data,
    ) -> Option<header::Message>;
}

/// Answers other devices' questions about your Resources.
///
/// The device that answers is the *Responder*. Put your data in a [`store::Store`], and pass it to
/// each call.
///
/// It must first learn who is asking: see [`add_peer`](Self::add_peer). It sends nothing and reads
/// no clock: you pass it messages and the time, and send what it returns.
///
/// # Examples
///
/// Another device reads a setting. `talk` carries messages, as in the crate's quick start:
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
/// assert_eq!(heard.len(), 1);
/// ```
///
/// # What it answers
///
/// It answers Get, Set (full and partial) and Start and End Subscription, with the statuses of
/// M2-103 Table 15:
///
/// - 404: a Resource or entry the store does not hold.
/// - 405: a read, change or subscription the entry does not allow.
/// - 400: a broken `resId` or paging rule, or data that is not the Resource's.
/// - 406: Flow Control on a Resource that does not offer it.
/// - 407: a change that needs Flow Control and does not use it.
/// - 415: an encoding or media type the entry does not list.
///
/// # Flow Control
///
/// A Get of a Resource with `fcOnGet` is answered a piece at a time, each waiting for an
/// acknowledgement (M2-103 §15).
///
/// A requested resend is honoured. A piece not acknowledged in 3 seconds is sent again, at most
/// three times, before a Terminate NAK. A Set with `flowControl` is acknowledged piece by piece.
///
/// # Busy Resources
///
/// [`begin_timeout_wait`](Self::begin_timeout_wait) says a Resource cannot be answered yet
/// (M2-103 §12.2.1). The request is kept and the sender asked to wait.
///
/// [`end_timeout_wait`](Self::end_timeout_wait) answers what was kept. A sender's own request to
/// wait extends how long a message of yours waits.
///
/// # Subscription messages
///
/// A device takes only so many requests at once (§5.3). Messages that cannot go yet are queued, one
/// item for each Subscription.
///
/// Later changes are folded into a queued `partial`. If they cannot merge, or exceed 64, it becomes
/// a `full` of the current data, or a `notify` if that does not fit one message. Nothing is
/// dropped.
#[derive(Debug)]
pub struct Responder {
    own: Muid,
    settings: Settings,
    device: Option<Box<dyn StateDevice>>,
    reply_message: Option<Box<dyn ReplyMessage>>,
    peers: Vec<Peer>,
    reassembler: Reassembler,
    /// The messages the reassembler dropped in one `on_timeout`, kept to reuse its room.
    expired: Vec<chunk::Expired>,
    subs: Vec<Answered>,
    outgoing: Vec<Outgoing>,
    queue: Vec<Queued>,
    streams: Vec<Stream>,
    busy: Vec<(crate::inquiry::Target, timeout::Wait)>,
    deferred: Vec<Deferred>,
    next_sub: u32,
    refused: Losses,
}

/// The status a request is answered with, and the explanation.
type Refusal = (status::Code, String);

fn refusal(status: status::Code, why: impl Into<String>) -> Refusal {
    (status, why.into())
}

/// The answer to an inquiry the rules of its Resource refuse, with the status of
/// M2-103 Table 15 for the rule it breaks.
fn refused(error: crate::inquiry::RefusedError) -> Refusal {
    let status = match &error {
        crate::inquiry::RefusedError::NotListed(_) => status::Code::ResourceNotFound,
        crate::inquiry::RefusedError::CannotGet(_)
        | crate::inquiry::RefusedError::CannotSet { .. }
        | crate::inquiry::RefusedError::CannotSubscribe(_) => status::Code::ResourceNotAllowed,
        crate::inquiry::RefusedError::FlowControlNotDeclared(_) => {
            status::Code::FlowControlNotSupported
        }
        crate::inquiry::RefusedError::EncodingNotDeclared { .. }
        | crate::inquiry::RefusedError::MediaTypeNotDeclared { .. } => {
            status::Code::UnsupportedMediaType
        }
        // The Initiator's `inquiry::Set::full` raises WrongResource; a Set
        // the Responder reads is built from its own header and data.
        crate::inquiry::RefusedError::ResIdRequired(_)
        | crate::inquiry::RefusedError::ResIdUnused(_)
        | crate::inquiry::RefusedError::NotPaginable(_)
        | crate::inquiry::RefusedError::CannotPaginate(_)
        | crate::inquiry::RefusedError::WrongResource { .. } => status::Code::BadRequest,
    };
    refusal(status, error.to_string())
}

/// The Resource an inquiry names, and the entry that judges it: the store's, or
/// ResourceList's own.
fn target_of<'s>(
    store: &'s store::Store,
    request: &header::Request,
) -> Result<(crate::inquiry::Target, Cow<'s, resource_list::Entry>), Refusal> {
    let resource = resource::Resource::from_name(&request.resource);
    let entry = judging_entry(store.entry(&resource), &resource).map_err(refused)?;
    let target = link_target(&resource, request.res_id.as_ref()).map_err(refused)?;
    Ok((target, entry))
}

/// The Get an inquiry asks for, with no Flow Control, and the entry that judges it.
fn resolve<'s>(
    store: &'s store::Store,
    request: &header::Request,
) -> Result<(crate::inquiry::Get, Cow<'s, resource_list::Entry>), Refusal> {
    let (target, entry) = target_of(store, request)?;
    let mut get = crate::inquiry::Get::new(target)
        .with_mutual_encoding(request.mutual_encoding.unwrap_or(Mutual::Ascii));
    if let Some(page) = request.page {
        get = get.with_page(page);
    }
    Ok((get, entry))
}

/// Whether one pointer is a proper prefix of the other, by tokens, so the order of
/// two changes decides the result.
pub(super) fn is_nested(a: &JsonPointer, b: &JsonPointer) -> bool {
    let (a, b): (Vec<String>, Vec<String>) = (a.tokens().collect(), b.tokens().collect());
    let short = a.len().min(b.len());
    a != b && a[..short] == b[..short]
}

/// The changes `old` then `new` make, as one change, or `None` when they cannot
/// be one: a pointer inside another, or too many.
pub(super) fn merged(old: &PartialUpdate, new: &PartialUpdate) -> Option<PartialUpdate> {
    let clash = old
        .iter()
        .any(|(a, _)| new.iter().any(|(b, _)| is_nested(a, b)));
    if clash {
        return None;
    }
    let mut all = old.clone();
    for (pointer, value) in new.iter() {
        all = all.with(pointer.clone(), value.clone());
    }
    (all.iter().count() <= MAX_QUEUED_CHANGES).then_some(all)
}

/// The Set `request_id` of `peer` is sending.
fn set_stream(peer: Muid, request_id: RequestId) -> Key {
    Key {
        peer,
        kind: MessageKind::SET_INQUIRY,
        request_id,
    }
}

impl Responder {
    /// Creates a responder that answers as the device with MUID `own`.
    ///
    /// The data lives in a [`store::Store`] that you pass to each method.
    ///
    /// See the [type example](Responder#examples).
    #[must_use]
    pub fn new(own: Muid, settings: Settings) -> Self {
        Self {
            own,
            settings,
            device: None,
            reply_message: None,
            peers: Vec::new(),
            reassembler: Reassembler::new(settings.reassembly),
            expired: Vec::new(),
            subs: Vec::new(),
            outgoing: Vec::new(),
            queue: Vec::new(),
            streams: Vec::new(),
            busy: Vec::new(),
            deferred: Vec::new(),
            next_sub: 1,
            refused: Losses::ZERO,
        }
    }

    /// Returns how many Subscription requests were refused for want of room.
    ///
    /// The room is [`max_subscriptions`](Settings::max_subscriptions).
    ///
    /// # Examples
    ///
    /// This synth keeps one Subscription, so a second is refused:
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
    /// keyboard.subscribe(&inquiry::Get::new(local_on.clone()), now, &mut out).unwrap();
    /// keyboard.subscribe(&inquiry::Get::new(local_on), now, &mut out).unwrap();
    /// talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// assert_eq!(synth.losses(), tutti_units::Losses::lost(1));
    /// ```
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.refused
    }

    /// Lets your device accept or refuse the States other devices send (M2-111 §3.3).
    ///
    /// It also gives each accepted State its revision and time. Without it every State is accepted,
    /// with no stamp.
    ///
    /// See [`StateDevice`] for what you implement, with an example.
    #[must_use]
    pub fn state_device(mut self, device: Box<dyn StateDevice>) -> Self {
        self.device = Some(device);
        self
    }

    /// Sets who writes the text of a reply to a Set, such as after a button was pressed
    /// (M2-103 §13.1.1, §13.1.2).
    ///
    /// The Initiator shows it to the user. Without one, a reply has no text.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Message;
    /// use tutti_midi_ci_pe::inquiry::Target;
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::responder::ReplyMessage;
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::{Responder, responder};
    ///
    /// #[derive(Debug)]
    /// struct Saved;
    ///
    /// impl ReplyMessage for Saved {
    ///     fn message(&mut self, _: &Target, _: &Data) -> Option<Message> {
    ///         Message::new("Saved")
    ///     }
    /// }
    /// # let settings = responder::Settings {
    /// #     capabilities: Capabilities::new(SimultaneousRequests::new(4).unwrap()),
    /// #     reassembly: ReassemblyLimits {
    /// #         streams: MessageLimit::new(8).unwrap(),
    /// #         bytes: BufferLimit::new(1 << 16).unwrap(),
    /// #     },
    /// #     body_limit: BodyLimit::new(1 << 16).unwrap(),
    /// #     max_subscriptions: 4,
    /// # };
    ///
    /// let responder = Responder::new(Muid::new(1).unwrap(), settings).reply_message(Box::new(Saved));
    /// ```
    #[must_use]
    pub fn reply_message(mut self, message: Box<dyn ReplyMessage>) -> Self {
        self.reply_message = Some(message);
        self
    }

    /// Returns the active Subscriptions: each Id, who holds it, and what it is to.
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
    /// keyboard.subscribe(&inquiry::Get::new(local_on.clone()), now, &mut out).unwrap();
    /// talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    ///
    /// let (_, who, what) = synth.subscriptions().next().unwrap();
    /// assert_eq!((who, what), (keyboard_muid, &local_on));
    /// ```
    pub fn subscriptions(
        &self,
    ) -> impl Iterator<Item = (&SubscribeId, Muid, &crate::inquiry::Target)> {
        self.subs.iter().map(|s| (&s.id, s.peer, &s.target))
    }

    /// Returns how many Subscription messages are waiting to be sent to `peer`.
    ///
    /// # Examples
    ///
    /// With nothing changed, nothing waits:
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
    /// assert_eq!(synth.queued(keyboard_muid), 0);
    /// ```
    #[must_use]
    pub fn queued(&self, peer: Muid) -> usize {
        self.queue.iter().filter(|q| q.peer == peer).count()
    }

    /// Starts answering `peer`, which can receive messages of up to `max_sysex` bytes.
    ///
    /// Both come from MIDI-CI Discovery. Messages from a device that was never added are ignored.
    ///
    /// Adding a known device again only updates the size. Its Subscriptions stay. Only an
    /// Invalidate MUID ends them without a message (M2-103 §11.5); see
    /// [`invalidate_muid`](Self::invalidate_muid).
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
    /// let stranger = Muid::new(3).unwrap();
    /// assert!(!synth.is_discovered(stranger));
    /// synth.add_peer(stranger, size);
    /// assert!(synth.is_discovered(stranger));
    /// ```
    pub fn add_peer(&mut self, peer: Muid, max_sysex: ReceivableMaximumSysExMessageSize) {
        if let Some(known) = self.peers.iter_mut().find(|p| p.muid == peer) {
            known.max_sysex = max_sysex;
            return;
        }
        self.peers.push(Peer {
            muid: peer,
            max_sysex,
            takes: SimultaneousRequests::ONE,
            ids: RequestIds::default(),
        });
    }

    /// Returns whether this responder answers `peer`.
    ///
    /// See the example on [`add_peer`](Self::add_peer).
    #[must_use]
    pub fn is_discovered(&self, peer: Muid) -> bool {
        self.peer(peer).is_some()
    }

    /// Stops answering `peer` and drops its Subscriptions, sending nothing.
    ///
    /// Call it on an Invalidate MUID message (M2-103 §11.5).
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
    /// synth.invalidate_muid(keyboard_muid);
    /// assert!(!synth.is_discovered(keyboard_muid));
    /// ```
    pub fn invalidate_muid(&mut self, peer: Muid) {
        self.peers.retain(|p| p.muid != peer);
        self.subs.retain(|s| s.peer != peer);
        self.outgoing.retain(|o| o.peer != peer);
        self.queue.retain(|q| q.peer != peer);
        self.streams.retain(|s| s.peer != peer);
        self.deferred.retain(|d| d.received.peer != peer);
    }

    fn header(&self) -> Header {
        Header::new(self.own)
    }

    fn peer(&self, muid: Muid) -> Option<&Peer> {
        self.peers.iter().find(|p| p.muid == muid)
    }

    /// Says that `target` cannot be answered yet.
    ///
    /// A request for it is kept, and the sender is asked to wait `wait` more (M2-103 §12.2.1), as
    /// often as needed, until [`end_timeout_wait`](Self::end_timeout_wait).
    ///
    /// # Examples
    ///
    /// The answer waits, then is given:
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
    /// use tutti_midi_ci::timeout::Wait;
    ///
    /// synth.begin_timeout_wait(local_on.clone(), Wait::new(30).unwrap()); // 3 seconds
    /// let mut out = Vec::new();
    /// keyboard.get(&inquiry::Get::new(local_on.clone()), now, &mut out).unwrap();
    /// let (heard, _) = talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// assert!(heard.is_empty());
    ///
    /// let mut tells = Vec::new();
    /// synth.end_timeout_wait(&mut store, &local_on, now, &mut tells);
    /// let (heard, _) = talk(&mut keyboard, &mut synth, &mut store, Vec::new(), tells);
    /// assert_eq!(heard.len(), 1);
    /// ```
    pub fn begin_timeout_wait(&mut self, target: crate::inquiry::Target, wait: timeout::Wait) {
        match self.busy.iter_mut().find(|(t, _)| *t == target) {
            Some((_, old)) => *old = wait,
            None => self.busy.push((target, wait)),
        }
    }

    /// Says that `target` can be answered now, and answers the requests kept for it.
    ///
    /// See [`begin_timeout_wait`](Self::begin_timeout_wait).
    pub fn end_timeout_wait(
        &mut self,
        store: &mut store::Store,
        target: &crate::inquiry::Target,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        self.busy.retain(|(t, _)| t != target);
        let (kept, rest): (Vec<_>, Vec<_>) = core::mem::take(&mut self.deferred)
            .into_iter()
            .partition(|d| d.target == *target);
        self.deferred = rest;
        for deferred in kept {
            self.complete(store, deferred.received, now, out);
        }
    }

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
    /// assert_eq!(synth.deadline(), None);
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.outgoing
            .iter()
            .map(|o| o.wait)
            .chain(self.streams.iter().map(|s| s.wait))
            .flatten()
            .chain(self.deferred.iter().filter_map(|d| d.renew))
            .chain(self.reassembler.deadline())
            .min()
    }

    /// Acts on everything that has waited too long, given the current time.
    ///
    /// - A request whose next piece is late is dropped, and a NAK sent.
    /// - A Subscription message with no reply is forgotten, and the queue moves on.
    /// - An unacknowledged Flow Control piece is resent, or the transfer ended.
    /// - A sender waiting on a busy Resource is asked to wait more.
    ///
    /// # Examples
    ///
    /// With nothing waiting, nothing happens:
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
    /// synth.on_timeout(&mut store, Instant::from_micros(3_000_000), &mut out);
    /// assert!(out.is_empty());
    /// ```
    pub fn on_timeout(
        &mut self,
        store: &mut store::Store,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let mut expired = core::mem::take(&mut self.expired);
        self.reassembler.on_timeout(now, &mut expired);
        for expired in expired.drain(..) {
            out.extend([self.signal(expired.peer, expired.kind, expired.send)]);
        }
        self.expired = expired;
        let (live, expired): (Vec<_>, Vec<_>) = core::mem::take(&mut self.outgoing)
            .into_iter()
            .partition(|o| !has_passed(o.wait, now));
        self.outgoing = live;
        for o in expired {
            self.release(o.peer, o.id);
            self.drain(store, o.peer, now, out);
        }
        self.streams_timed_out(now, out);
        for at in 0..self.deferred.len() {
            if has_passed(self.deferred[at].renew, now) {
                let d = &mut self.deferred[at];
                d.renew = now.checked_add(d.wait.duration());
                let (peer, id, wait) = (d.received.peer, d.received.request_id, d.wait);
                let kind = d.received.kind;
                out.extend([self.signal(
                    peer,
                    kind,
                    Signal::TimeoutWait {
                        request_id: id,
                        wait,
                        chunk: None,
                    },
                )]);
            }
        }
    }

    fn streams_timed_out(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        let mut at = 0;
        while at < self.streams.len() {
            if !has_passed(self.streams[at].wait, now) {
                at += 1;
                continue;
            }
            if self.streams[at].resends < MAX_RESENDS {
                self.resend(at, now, out);
                at += 1;
            } else {
                let s = self.streams.remove(at);
                let signal = Signal::Terminate {
                    request_id: s.id,
                    ended_by: Role::Responder,
                };
                out.extend([self.signal(s.peer, MessageKind::GET_INQUIRY, signal)]);
            }
        }
    }

    fn resend(&mut self, at: usize, now: Instant, out: &mut impl Extend<Action>) {
        let s = &mut self.streams[at];
        s.resends += 1;
        s.wait = now.checked_add(TIMEOUT);
        let (peer, chunk) = (s.peer, s.chunks[s.sent - 1].clone());
        self.send_chunks(peer, MessageKind::GET_REPLY, vec![chunk], out);
    }

    /// Handles one MIDI-CI message received from another device.
    ///
    /// Messages addressed elsewhere, or from a device not [added](Self::add_peer), are ignored.
    /// What to do next is added to `out`.
    ///
    /// See the [type example](Responder#examples), where `talk` feeds it.
    pub fn on_message(
        &mut self,
        store: &mut store::Store,
        decoded: &Decoded,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let Decoded::Message(message) = decoded else {
            return;
        };
        let source = message.header().source;
        if message.destination() != Destination::Muid(self.own) || self.peer(source).is_none() {
            return;
        }
        match message {
            ci_message::Message::PropertyExchange(message) => match message {
                property_exchange::Message::CapabilitiesInquiry(inquiry) => {
                    if let Some(peer) = self.peers.iter_mut().find(|p| p.muid == source) {
                        peer.takes = inquiry.capabilities.simultaneous_requests;
                    }
                    out.extend([Action::Send(ci_message::Message::PropertyExchange(
                        property_exchange::Message::CapabilitiesReply(
                            property_exchange::CapabilitiesReply {
                                header: self.header(),
                                destination: source,
                                capabilities: self.settings.capabilities,
                            },
                        ),
                    ))]);
                    self.drain(store, source, now, out);
                }
                property_exchange::Message::CapabilitiesReply(_)
                | property_exchange::Message::Notify(_) => {}
                row => {
                    if let Some((kind, chunk)) = row.kind().zip(row.chunk()) {
                        self.on_chunk(store, source, kind, chunk.clone(), now, out);
                    }
                }
            },
            ci_message::Message::Management(management::Message::Ack(management::Ack {
                ack,
                ..
            })) => {
                if let Some((transaction, signal)) = Signal::from_ack(ack) {
                    self.on_signal(store, source, transaction, signal, now, out);
                }
            }
            ci_message::Message::Management(management::Message::Nak(management::Nak {
                nak,
                ..
            })) => {
                if let Some((transaction, signal)) = Signal::from_nak(nak) {
                    self.on_signal(store, source, transaction, signal, now, out);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
