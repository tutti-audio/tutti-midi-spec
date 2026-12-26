//! Requests and replies with one device, with bodies as raw bytes.
//!
//! This is the layer under [`crate::Initiator`], which you should use unless you need raw bytes.
//! Its [`Initiator`] asks one device (the *Responder*) to read or set a named thing, and follows
//! each answer.
//!
//! A request travels as a small JSON header and a body, cut into as many MIDI messages as it needs.
//! It sends nothing and reads no clock: you carry its messages and pass it the time (M2-101 §8,
//! M2-103 §5, §9 to §12, §15).
//!
//! # Examples
//!
//! Creating one gives the first message to send, which asks what the other device can do:
//!
//! ```
//! use tutti_midi_ci::Action;
//! use tutti_midi_ci::Muid;
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
//! use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
//! use tutti_midi_ci_pe::encoding::BodyLimit;
//! use tutti_midi_ci_pe::transaction::{Event, Initiator, Settings};
//! use tutti_ump::Instant;
//!
//! let settings = Settings {
//!     capabilities: Capabilities::new(SimultaneousRequests::new(4).unwrap()),
//!     receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize::new(512).unwrap(),
//!     reassembly: ReassemblyLimits {
//!         streams: MessageLimit::new(8).unwrap(),
//!         bytes: BufferLimit::new(1 << 16).unwrap(),
//!     },
//!     body_limit: BodyLimit::new(1 << 16).unwrap(),
//! };
//! let mut out: Vec<Action<Event>> = Vec::new();
//! let now = Instant::from_micros(0);
//! let device = Initiator::new(Muid::new(1).unwrap(), Muid::new(2).unwrap(), settings, now, &mut out);
//!
//! assert!(matches!(out.as_slice(), [Action::Send(_)]));
//! // The other device has 3 seconds to answer.
//! assert_eq!(device.deadline(), Some(Instant::from_micros(3_000_000)));
//! ```
//!
//! # Words
//!
//! A *Resource* is one named thing that can be read or set. The *MUID* is the 28-bit random address
//! a device gives itself. A *Subscription* asks to be told when a Resource changes.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::iter;
use tutti_midi_ci::Action;
use tutti_midi_ci::management;
use tutti_midi_ci::management::InquiryError;
use tutti_midi_ci::property_exchange;
use tutti_midi_ci::property_exchange::Role;
use tutti_midi1::sysex::eight_bit;
use tutti_ump::Instant;

use tutti_midi_ci::Muid;
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::header::Header;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::message::Decoded;
use tutti_midi_ci::property_exchange as ci_property_exchange;
use tutti_midi_ci::property_exchange::Capabilities;
use tutti_midi_ci::property_exchange::CapabilitiesInquiry;
use tutti_midi_ci::property_exchange::Chunk;
use tutti_midi_ci::property_exchange::ChunkNumber;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_ci::property_exchange::RequestId;
use tutti_midi_ci::property_exchange::RequestIds;
use tutti_midi_ci::property_exchange::SimultaneousRequests;
use tutti_midi_ci::timeout;

use crate::chunk::{
    self, FlowControl, Key, Reassembler, ReassemblyError, ReassemblyLimits, SplitError,
    split_message,
};
use crate::encoding::{BodyError, BodyLimit, Mutual, decode_body, encode_body};
use crate::header::{self, Change, MediaType, ResourceId, ResourceName, SubscribeId};
use crate::status::{self, Signal, TIMEOUT};
use tutti_midi_ci::handshake::Handshake;
use tutti_midi_ci::link::Link;
use tutti_midi_ci::timeout::earlier;
use tutti_midi_ci::timeout::has_passed;

/// The most times a chunk is sent again, whether for a NAK or for the lack of an
/// ACK, before the transaction ends (M2-103 §15.5: it fails after three).
pub(crate) const MAX_RESENDS: u8 = 3;

/// The extra time a Notify with the Timeout Wait status adds: the message names
/// no period, and one more [`TIMEOUT`] keeps the transaction open as long as
/// a request that was waiting for the first (3 seconds, 30 tenths).
const NOTIFY_WAIT: timeout::Wait = timeout::Wait::new(30).unwrap();

/// The limits and sizes an [`Initiator`] works with (M2-103 §5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Settings {
    /// How many requests of the other device's this one takes at once (M2-103 §5.3).
    pub capabilities: Capabilities,
    /// The largest message the other device can receive, from its Discovery Reply (M2-101 §8.3).
    pub receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    /// The most that replies and Subscription messages may buffer while their pieces arrive.
    pub reassembly: ReassemblyLimits,
    /// The largest body accepted after decoding. A few compressed bytes can expand to a great many.
    pub body_limit: BodyLimit,
}

/// A request to read a Resource, or to subscribe to it (M2-103 §11.1).
///
/// # Examples
///
/// Reading a Resource with no options:
///
/// ```
/// use tutti_midi_ci_pe::header::ResourceName;
/// use tutti_midi_ci_pe::transaction::Get;
///
/// let get = Get::new(ResourceName::new("DeviceInfo").unwrap());
/// assert_eq!((get.res_id, get.page, get.body_limit), (None, None, None));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Get {
    /// The name of the Resource asked for.
    pub resource: ResourceName,
    /// Which entry, for a Resource that has several (M2-103 §8.5).
    pub res_id: Option<ResourceId>,
    /// Which part of a list to send (M2-103 §8.6.2).
    pub page: Option<header::Page>,
    /// How the reply's body should be encoded. ASCII, the default, is left out of the header
    /// (§6.1.6).
    pub mutual_encoding: Mutual,
    /// Whether the reply waits for an acknowledgement of each piece (*Flow Control*, M2-103 §15.2).
    pub flow_control: FlowControl,
    /// The largest reply body this request takes, or `None` for no limit of its own.
    ///
    /// A reply that grows past it ends the request with [`TransactionError::TooLarge`], and the
    /// other device is told to stop (M2-103 §10.2).
    pub body_limit: Option<BodyLimit>,
}

impl Get {
    /// Creates a request for `resource`: ASCII, no entry, no page, no Flow Control.
    ///
    /// See [`Get`] for an example.
    #[must_use]
    pub fn new(resource: ResourceName) -> Self {
        Self {
            resource,
            res_id: None,
            page: None,
            mutual_encoding: Mutual::Ascii,
            flow_control: FlowControl::Off,
            body_limit: None,
        }
    }

    fn request(&self) -> header::Request {
        let mut request = header::Request::new(self.resource.clone());
        request.res_id = self.res_id.clone();
        request.page = self.page;
        request.mutual_encoding =
            (self.mutual_encoding != Mutual::Ascii).then_some(self.mutual_encoding);
        request.flow_control = self.flow_control;
        request
    }
}

/// A request to change a Resource (M2-103 §10).
///
/// # Examples
///
/// Turning local control off, as raw JSON bytes:
///
/// ```
/// use tutti_midi_ci_pe::header::{Change, ResourceName};
/// use tutti_midi_ci_pe::transaction::Set;
///
/// let set = Set::new(ResourceName::new("LocalOn").unwrap(), b"false".to_vec());
/// // A whole replacement, unless you say otherwise.
/// assert_eq!(set.scope, Change::Full(()));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    /// The name of the Resource to change.
    pub resource: ResourceName,
    /// Which entry, for a Resource that has several (M2-103 §8.5).
    pub res_id: Option<ResourceId>,
    /// Whether the body replaces all the data or changes part of it (a Partial Set, M2-103 §10.2).
    pub scope: Change,
    /// How the body is encoded on the wire.
    pub mutual_encoding: Mutual,
    /// Whether each piece waits for an acknowledgement before the next (M2-103 §15.3).
    pub flow_control: FlowControl,
    /// The media type of a body that is not JSON (M2-103 §7.5).
    pub media_type: Option<MediaType>,
    /// The new data, before encoding.
    pub body: Vec<u8>,
}

impl Set {
    /// Creates a request that replaces the data of `resource` with `body`, in ASCII, with no Flow
    /// Control.
    ///
    /// See [`Set`] for an example.
    #[must_use]
    pub fn new(resource: ResourceName, body: Vec<u8>) -> Self {
        Self {
            resource,
            res_id: None,
            scope: Change::Full(()),
            mutual_encoding: Mutual::Ascii,
            flow_control: FlowControl::Off,
            media_type: None,
            body,
        }
    }

    fn request(&self) -> header::Request {
        let mut request = header::Request::new(self.resource.clone());
        request.res_id = self.res_id.clone();
        request.mutual_encoding =
            (self.mutual_encoding != Mutual::Ascii).then_some(self.mutual_encoding);
        request.flow_control = self.flow_control;
        request.set_scope = self.scope;
        request.media_type = self.media_type.clone();
        request
    }
}

/// One thing to ask of the other device (M2-103 §5.1).
///
/// Pass it to [`Initiator::send`].
#[derive(Clone, Debug, PartialEq)]
pub enum Inquiry {
    /// Read a Resource (Inquiry: Get Property Data).
    Get(Get),
    /// Change a Resource (Inquiry: Set Property Data).
    Set(Set),
    /// Ask to be told when a Resource changes.
    Subscribe(Get),
    /// End a Subscription.
    Unsubscribe(SubscribeId),
}

/// Why [`Initiator::send`] refused to make a request (M2-103 §5.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The other device has not yet answered the first question, so nothing else may be asked
    /// (M2-103 §3.2).
    #[error("the peer's Property Exchange Capabilities are not known yet")]
    CapabilitiesPending,
    /// The first question timed out or was refused.
    #[error("the peer did not give its Property Exchange Capabilities")]
    CapabilitiesUnavailable,
    /// The other device is already answering as many requests as it takes at once (M2-103 §5.3).
    #[error("the peer takes {limit} requests at once and that many are in flight")]
    TooManyRequests {
        /// How many it takes at once.
        limit: SimultaneousRequests,
    },
    /// The request cannot be cut into messages that fit.
    #[error(transparent)]
    Split(#[from] SplitError),
    /// The body cannot be encoded.
    #[error(transparent)]
    Body(#[from] BodyError),
    /// No such Subscription is active.
    #[error("no subscription {0}")]
    UnknownSubscription(SubscribeId),
}

/// The answer to a request: a status, a header and a decoded body (M2-103 §5.1).
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// The JSON header of the reply.
    pub header: header::Reply,
    /// The body, decoded; empty if the reply has none.
    pub body: Vec<u8>,
}

impl Reply {
    /// Returns the numbered status of the reply, such as 200 for success (M2-103 §7.4.1).
    #[must_use]
    pub fn status(&self) -> status::Code {
        self.header.status
    }
}

/// Why a reply could not be read (M2-103 §7.4).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ReplyError {
    /// Its pieces were refused.
    #[error(transparent)]
    Chunks(#[from] ReassemblyError),
    /// The sender gave the message up, with a last piece numbered 0 (M2-101 §8.3).
    #[error("the reply was abandoned by its sender")]
    Abandoned,
    /// Its header is not that of a reply.
    #[error("the Header Data is not a reply")]
    NotAReply,
    /// Its status is one only a Notify message uses (M2-103 §7.4.1, §12).
    #[error("{0:?} is not a Reply status")]
    NotAReplyStatus(status::Code),
    /// The body does not decode in the encoding the reply names.
    #[error(transparent)]
    Body(#[from] BodyError),
    /// A successful reply to Start Subscription names no Subscription Id (M2-103 §11.1).
    #[error("the reply to Start Subscription has no subscribeId")]
    NoSubscribeId,
}

/// Why a request did not end in a successful reply.
///
/// Success, a status of 200 or 201, is `Ok` with a [`Reply`] (M2-103 §7.4.1).
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TransactionError {
    /// The status is 341, 342 or 343, "try again". Retrying is up to you.
    #[error("the Responder asks for a retry")]
    Retry(Box<Reply>),
    /// The status is a failure, 400 to 500.
    #[error("the Responder failed the request")]
    Failed(Box<Reply>),
    /// The request was ended by a "stop" message, the Terminate NAK (M2-103 §12.1).
    ///
    /// The other device may send it, or this one after a piece was never acknowledged.
    #[error("the transaction was terminated by the {0:?}")]
    Terminated(Role),
    /// The reply grew past the request's body limit, and the other device was told to stop (M2-103
    /// §10.2).
    #[error("the reply is over the body limit")]
    TooLarge(BodyLimit),
    /// The other device sent a NAK for another failure: out of sequence, malformed or a timeout.
    #[error("the Responder refused with {0:?}")]
    Refused(Signal),
    /// No answer came in time (M2-103 §12.2).
    #[error("no reply within the timeout")]
    TimedOut,
    /// The reply could not be understood.
    #[error("the reply could not be read")]
    Unreadable(#[from] ReplyError),
}

/// What an active Subscription is to (M2-103 §11).
#[derive(Clone, Debug, PartialEq)]
pub struct Subscribed {
    /// The name of the Resource.
    pub resource: ResourceName,
    /// Which entry of the Resource.
    pub res_id: Option<ResourceId>,
}

/// A message about a Subscription, sent by the other device (M2-103 §11.1, Table 39).
///
/// These four are all a Responder can say about one (§11.2). Each has already been answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Subscription {
    /// `partial`: part of the data changed. The bytes follow the format of a Partial Set.
    Partial {
        /// Which Subscription.
        subscribe_id: SubscribeId,
        /// The Resource it is to.
        resource: ResourceName,
        /// The decoded change, or why it did not decode.
        ///
        /// The message is still answered as a success. Get the Resource again to stay in step
        /// (§11.2).
        data: Result<Vec<u8>, BodyError>,
        /// The media type of a body that is not JSON (§7.5).
        media_type: Option<MediaType>,
    },
    /// `full`: the whole data follows.
    Full {
        /// Which Subscription.
        subscribe_id: SubscribeId,
        /// The Resource it is to.
        resource: ResourceName,
        /// The decoded data, or why it did not decode (§11.2).
        data: Result<Vec<u8>, BodyError>,
        /// The media type of a body that is not JSON (§7.5).
        media_type: Option<MediaType>,
    },
    /// `notify`: something changed; read the Resource again (M2-103 §11.1).
    Notify {
        /// Which Subscription.
        subscribe_id: SubscribeId,
        /// The Resource it is to.
        resource: ResourceName,
    },
    /// `end`: the other device ended the Subscription, which is now gone.
    End {
        /// Which Subscription.
        subscribe_id: SubscribeId,
        /// The Resource it is to.
        resource: ResourceName,
    },
}

/// Something that happened, for your program to act on (M2-103 §5.1).
///
/// An [`Initiator`] puts these in the actions it returns. Code that wraps one passes on those it
/// does not handle.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// The first question ended.
    ///
    /// `Ok` means requests may be made. `Err` means a NAK, or no reply within [`TIMEOUT`].
    Capabilities(Result<Capabilities, InquiryError>),
    /// A request ended, with a reply or without one.
    Reply {
        /// The number [`send`](Initiator::send) returned. It may be given to a new request now.
        request_id: RequestId,
        /// How it ended.
        result: Result<Reply, TransactionError>,
    },
    /// The other device sent a Subscription message.
    Subscription(Subscription),
}

#[derive(Clone, Debug)]
enum Work {
    Get {
        flow: FlowControl,
        limit: Option<BodyLimit>,
    },
    Set {
        chunks: Vec<Chunk>,
        /// How many chunks have been sent: the last is the one in flight.
        sent: usize,
        flow: FlowControl,
        resends: u8,
    },
    Subscribe {
        resource: ResourceName,
        res_id: Option<ResourceId>,
        flow: FlowControl,
    },
    Unsubscribe,
}

impl Work {
    fn transaction(&self) -> ci_property_exchange::Transaction {
        match self {
            Self::Get { .. } => ci_property_exchange::Transaction::Get,
            Self::Set { .. } => ci_property_exchange::Transaction::Set,
            Self::Subscribe { .. } | Self::Unsubscribe => {
                ci_property_exchange::Transaction::Subscription
            }
        }
    }

    fn reply_kind(&self) -> MessageKind {
        MessageKind {
            transaction: self.transaction(),
            reply: true,
        }
    }

    fn flow(&self) -> FlowControl {
        match self {
            Self::Get { flow, .. } | Self::Subscribe { flow, .. } | Self::Set { flow, .. } => *flow,
            Self::Unsubscribe => FlowControl::Off,
        }
    }
}

#[derive(Clone, Debug)]
struct InFlight {
    id: RequestId,
    work: Work,
    wait: Option<Instant>,
}

/// The asking side of Property Exchange with one device, the *Initiator* (M2-103 §5.1).
///
/// Make one per device whose Discovery Reply says it speaks Property Exchange. Route to it every
/// decoded message of that connection's Group.
///
/// Send each [`Action::Send`], and call [`on_timeout`](Self::on_timeout) at
/// [`deadline`](Self::deadline). Drop it when the device is lost or its MUID changes. An Invalidate
/// MUID ends every Subscription without a message (M2-103 §11.5).
///
/// # Examples
///
/// Asking a synth whether local control is on. `talk` carries messages, as in the crate's quick
/// start:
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
/// # use tutti_midi_ci::Action;
/// # use tutti_midi_ci_pe::header::ResourceName;
/// # use tutti_midi_ci_pe::transaction::{Event, Initiator, Inquiry};
/// # fn talk(
/// #     keyboard: &mut Initiator,
/// #     synth: &mut Responder,
/// #     store: &mut Store,
/// #     mut asks: Vec<Action<Event>>,
/// # ) -> Vec<Event> {
/// #     let now = Instant::from_micros(0);
/// #     let (mut heard, mut tells) = (Vec::new(), Vec::new());
/// #     while !asks.is_empty() {
/// #         for action in std::mem::take(&mut asks) {
/// #             match action {
/// #                 Action::Send(m) => synth.on_message(store, &Decoded::Message(m), now, &mut tells),
/// #                 Action::Event(e) => heard.push(e),
/// #             }
/// #         }
/// #         for action in std::mem::take(&mut tells) {
/// #             if let responder::Action::Send(m) = action {
/// #                 keyboard.on_message(&Decoded::Message(m), now, &mut asks);
/// #             }
/// #         }
/// #     }
/// #     heard
/// # }
/// # let mut out = Vec::new();
/// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
/// # let local_on = ResourceName::from(Defined::LocalOn);
/// talk(&mut keyboard, &mut synth, &mut store, out);
///
/// let mut out = Vec::new();
/// let get = transaction::Get::new(local_on);
/// let id = keyboard.send(Inquiry::Get(get), now, &mut out).unwrap();
/// let heard = talk(&mut keyboard, &mut synth, &mut store, out);
/// let [Event::Reply { request_id, result: Ok(reply) }] = heard.as_slice() else {
///     panic!("no reply: {heard:?}");
/// };
/// assert_eq!(*request_id, id);
/// assert_eq!(reply.body, b"true");
/// ```
///
/// # Asking first
///
/// [`new`](Self::new) asks what the device can do (Inquiry: Property Exchange Capabilities).
/// Nothing else may be asked until it answers (M2-101 §8.5, M2-103 §3.2).
///
/// The answer says how many requests it takes at once, and which version it follows.
///
/// # Request numbers
///
/// Each request gets one of 128 numbers, the *Request ID* (M2-103 §5.3). No two requests in
/// progress share one.
///
/// The number comes free when the request ends. The next given is the one after the last, so
/// numbers are reused as late as possible.
///
/// # Timing
///
/// A reply, or the next piece of one, must arrive within [`TIMEOUT`], 3 seconds (M2-103 §12.2). A
/// message that arrives exactly at the deadline is late.
///
/// The other device may ask for more time (*Timeout Wait*), which is added to what is left
/// (§12.2.1). A request left unanswered ends [`TransactionError::TimedOut`], and a NAK says so
/// (§12.2.3).
///
/// # Flow Control
///
/// Under *Flow Control* each piece of a Set waits for the device to ask for the next (M2-103
/// §15.3). The reply acknowledges the last.
///
/// A piece is sent again if the device asks (§15.4), or after [`TIMEOUT`]. When a third resend
/// fails, a Terminate NAK ends the request (§15.5).
///
/// # Subscriptions
///
/// Starting one looks like a Get (M2-103 §11). The reply names a Subscription Id.
///
/// The device's later messages are answered for you (§11.2) and reported as [`Subscription`]. An
/// end by either side removes the Subscription.
///
/// # The old Notify message
///
/// Older devices send a Notify message, sub-ID#2 `0x3F` (M2-101 §8.13, M2-103 §12). It names only a
/// Request ID, and nothing is sent back.
///
/// It acts on the request with that ID, and on a Subscription message from the device with it:
///
/// - 144 ends the request ([`TransactionError::Terminated`]) and drops the message.
/// - 408 ends it as a timeout ([`TransactionError::Refused`]) and drops it.
/// - 100 gives it one more [`TIMEOUT`].
/// - Any other status, or an unknown ID, changes nothing.
///
/// # Messages that are ignored
///
/// A message from another device, or not addressed to this one, changes nothing. A piece that
/// cannot be read never arrives here, so its request times out.
#[derive(Debug)]
pub struct Initiator {
    link: Link,
    settings: Settings,
    /// The Capabilities Inquiry: waiting, or answered with what the peer reported.
    phase: Handshake<Capabilities>,
    ids: RequestIds,
    pending: Vec<InFlight>,
    reassembler: Reassembler,
    /// The Subscription Ids the Responder may address, which decide how a
    /// Subscription message is answered; the typed target and the data of each are in
    /// the resource initiator's table.
    subscriptions: Vec<(SubscribeId, Subscribed)>,
    /// The messages the reassembler dropped in one `on_timeout`, kept to reuse its room.
    expired: Vec<chunk::Expired>,
}

impl Initiator {
    /// Creates an initiator for the device with MUID `peer`, speaking as MUID `own`.
    ///
    /// The first message to send, which asks what the device can do, is added to `out`. `now` is
    /// the current time, from any origin you keep to.
    ///
    /// See the [module example](self#examples).
    pub fn new(
        own: Muid,
        peer: Muid,
        settings: Settings,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Self {
        let mut initiator = Self {
            link: Link { own, peer },
            settings,
            phase: Handshake::Idle,
            ids: RequestIds::default(),
            pending: Vec::new(),
            reassembler: Reassembler::new(settings.reassembly),
            subscriptions: Vec::new(),
            expired: Vec::new(),
        };
        initiator.inquire_capabilities(now, out);
        initiator
    }

    /// Returns the MUID of the other device.
    #[must_use]
    pub fn peer(&self) -> Muid {
        self.link.peer
    }

    /// Returns what the other device said it can do, or `None` before its reply.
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
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci_pe::header::ResourceName;
    /// # use tutti_midi_ci_pe::transaction::{Event, Initiator, Inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<Action<Event>>,
    /// # ) -> Vec<Event> {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut tells) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 Action::Send(m) => synth.on_message(store, &Decoded::Message(m), now, &mut tells),
    /// #                 Action::Event(e) => heard.push(e),
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             if let responder::Action::Send(m) = action {
    /// #                 keyboard.on_message(&Decoded::Message(m), now, &mut asks);
    /// #             }
    /// #         }
    /// #     }
    /// #     heard
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # let local_on = ResourceName::from(Defined::LocalOn);
    /// assert!(keyboard.capabilities().is_none());
    /// talk(&mut keyboard, &mut synth, &mut store, out);
    /// assert_eq!(keyboard.capabilities(), Some(&capabilities));
    /// ```
    #[must_use]
    pub fn capabilities(&self) -> Option<&Capabilities> {
        self.phase.reply()
    }

    /// Returns the active Subscriptions and what each is to.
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
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci_pe::header::ResourceName;
    /// # use tutti_midi_ci_pe::transaction::{Event, Initiator, Inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<Action<Event>>,
    /// # ) -> Vec<Event> {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut tells) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 Action::Send(m) => synth.on_message(store, &Decoded::Message(m), now, &mut tells),
    /// #                 Action::Event(e) => heard.push(e),
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             if let responder::Action::Send(m) = action {
    /// #                 keyboard.on_message(&Decoded::Message(m), now, &mut asks);
    /// #             }
    /// #         }
    /// #     }
    /// #     heard
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # let local_on = ResourceName::from(Defined::LocalOn);
    /// talk(&mut keyboard, &mut synth, &mut store, out);
    /// let mut out = Vec::new();
    /// let get = transaction::Get::new(local_on.clone());
    /// keyboard.send(Inquiry::Subscribe(get), now, &mut out).unwrap();
    /// talk(&mut keyboard, &mut synth, &mut store, out);
    ///
    /// let active: Vec<_> = keyboard.subscriptions().map(|(_, sub)| &sub.resource).collect();
    /// assert_eq!(active, [&local_on]);
    /// ```
    pub fn subscriptions(&self) -> impl Iterator<Item = (&SubscribeId, &Subscribed)> {
        self.subscriptions.iter().map(|(id, sub)| (id, sub))
    }

    /// Returns how many requests are waiting for their reply.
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
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci_pe::header::ResourceName;
    /// # use tutti_midi_ci_pe::transaction::{Event, Initiator, Inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<Action<Event>>,
    /// # ) -> Vec<Event> {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut tells) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 Action::Send(m) => synth.on_message(store, &Decoded::Message(m), now, &mut tells),
    /// #                 Action::Event(e) => heard.push(e),
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             if let responder::Action::Send(m) = action {
    /// #                 keyboard.on_message(&Decoded::Message(m), now, &mut asks);
    /// #             }
    /// #         }
    /// #     }
    /// #     heard
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # let local_on = ResourceName::from(Defined::LocalOn);
    /// talk(&mut keyboard, &mut synth, &mut store, out);
    /// let mut out = Vec::new();
    /// keyboard.send(Inquiry::Get(transaction::Get::new(local_on)), now, &mut out).unwrap();
    /// assert_eq!(keyboard.in_flight(), 1);
    /// talk(&mut keyboard, &mut synth, &mut store, out);
    /// assert_eq!(keyboard.in_flight(), 0);
    /// ```
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.pending.len()
    }

    /// Asks again what the other device can do; its answer replaces the earlier one.
    ///
    /// Use it after the first question failed.
    ///
    /// # Examples
    ///
    /// The device did not answer in time, so ask again:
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
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci_pe::header::ResourceName;
    /// # use tutti_midi_ci_pe::transaction::{Event, Initiator, Inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<Action<Event>>,
    /// # ) -> Vec<Event> {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut tells) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 Action::Send(m) => synth.on_message(store, &Decoded::Message(m), now, &mut tells),
    /// #                 Action::Event(e) => heard.push(e),
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             if let responder::Action::Send(m) = action {
    /// #                 keyboard.on_message(&Decoded::Message(m), now, &mut asks);
    /// #             }
    /// #         }
    /// #     }
    /// #     heard
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # let local_on = ResourceName::from(Defined::LocalOn);
    /// let later = Instant::from_micros(3_000_000);
    /// let mut events = Vec::new();
    /// keyboard.on_timeout(later, &mut events);
    /// assert!(matches!(events.as_slice(), [Action::Event(Event::Capabilities(Err(_)))]));
    ///
    /// let mut again = Vec::new();
    /// keyboard.inquire_capabilities(later, &mut again);
    /// assert!(matches!(again.as_slice(), [Action::Send(_)]));
    /// ```
    pub fn inquire_capabilities(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        self.phase.inquire(now, TIMEOUT, ());
        out.extend([Action::Send(ci_message::Message::PropertyExchange(
            property_exchange::Message::CapabilitiesInquiry(
                property_exchange::CapabilitiesInquiry {
                    header: self.header(),
                    destination: self.link.peer,
                    capabilities: self.settings.capabilities,
                },
            ),
        ))]);
    }

    /// Makes a request, and returns its Request ID.
    ///
    /// The ID names the request in [`Event::Reply`]. The messages to send are added to `out`. A
    /// refused request uses no ID.
    ///
    /// # Errors
    ///
    /// - [`Error::CapabilitiesPending`] before the other device has answered the first question.
    /// - [`Error::CapabilitiesUnavailable`] if that question failed.
    /// - [`Error::TooManyRequests`] if the device's limit of requests at once is reached.
    /// - [`Error::UnknownSubscription`] to end a Subscription that is not active.
    /// - [`Error::Split`] or [`Error::Body`] for a message that cannot be sent to this device.
    ///
    /// # Examples
    ///
    /// Asking before the device has answered is refused:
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
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci_pe::header::ResourceName;
    /// # use tutti_midi_ci_pe::transaction::{Event, Initiator, Inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<Action<Event>>,
    /// # ) -> Vec<Event> {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut tells) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 Action::Send(m) => synth.on_message(store, &Decoded::Message(m), now, &mut tells),
    /// #                 Action::Event(e) => heard.push(e),
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             if let responder::Action::Send(m) = action {
    /// #                 keyboard.on_message(&Decoded::Message(m), now, &mut asks);
    /// #             }
    /// #         }
    /// #     }
    /// #     heard
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # let local_on = ResourceName::from(Defined::LocalOn);
    /// let get = transaction::Get::new(local_on);
    /// let refused = keyboard.send(Inquiry::Get(get), now, &mut out);
    /// assert_eq!(refused, Err(transaction::Error::CapabilitiesPending));
    /// ```
    pub fn send(
        &mut self,
        call: Inquiry,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Result<RequestId, Error> {
        let capabilities = match self.phase {
            Handshake::Reply(capabilities) => capabilities,
            Handshake::Inquiring { .. } => return Err(Error::CapabilitiesPending),
            Handshake::Idle => return Err(Error::CapabilitiesUnavailable),
        };
        let unsubscribed = match &call {
            Inquiry::Unsubscribe(id) => Some(
                self.subscriptions
                    .iter()
                    .position(|(kept, _)| kept == id)
                    .ok_or_else(|| Error::UnknownSubscription(id.clone()))?,
            ),
            _ => None,
        };
        let id = self
            .ids
            .allocate(capabilities.simultaneous_requests)
            .ok_or(Error::TooManyRequests {
                limit: capabilities.simultaneous_requests,
            })?;
        let (work, to_send) = match self.build(id, call) {
            Ok(built) => built,
            Err(error) => {
                self.ids.release(id);
                return Err(error);
            }
        };
        if let Some(at) = unsubscribed {
            self.subscriptions.remove(at);
        }
        let kind = MessageKind {
            transaction: work.transaction(),
            reply: false,
        };
        out.extend(
            to_send
                .into_iter()
                .map(|chunk| self.send_chunk(kind, chunk)),
        );
        self.pending.push(InFlight {
            id,
            work,
            wait: now.checked_add(TIMEOUT),
        });
        Ok(id)
    }

    /// The work of a call and the chunks of its inquiry to send now: all of them,
    /// or the first of a Set under Flow Control, whose work holds the rest.
    fn build(&self, id: RequestId, call: Inquiry) -> Result<(Work, Vec<Chunk>), Error> {
        let split = |header: header::Data, body: &[u8]| {
            split_message(
                id,
                &header,
                body,
                self.settings.receivable_maximum_sysex_message_size,
            )
        };
        Ok(match call {
            Inquiry::Get(get) => (
                Work::Get {
                    flow: get.flow_control,
                    limit: get.body_limit,
                },
                split(header::Data::Request(get.request()), &[])?,
            ),
            Inquiry::Set(set) => {
                let body = encode_body(set.mutual_encoding, &set.body)?;
                let chunks = split(header::Data::Request(set.request()), &body)?;
                let sent = match set.flow_control {
                    FlowControl::On => 1,
                    FlowControl::Off => chunks.len(),
                };
                let first = chunks[..sent].to_vec();
                let work = Work::Set {
                    chunks,
                    sent,
                    flow: set.flow_control,
                    resends: 0,
                };
                (work, first)
            }
            Inquiry::Subscribe(get) => (
                Work::Subscribe {
                    resource: get.resource.clone(),
                    res_id: get.res_id.clone(),
                    flow: get.flow_control,
                },
                split(
                    header::Data::Subscription(header::Subscription::Start(get.request())),
                    &[],
                )?,
            ),
            Inquiry::Unsubscribe(subscribe_id) => {
                let end = header::Subscription::End {
                    subscribe_id,
                    ended_by: Some(Role::Initiator),
                    extra: Default::default(),
                };
                (
                    Work::Unsubscribe,
                    split(header::Data::Subscription(end), &[])?,
                )
            }
        })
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
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci_pe::header::ResourceName;
    /// # use tutti_midi_ci_pe::transaction::{Event, Initiator, Inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<Action<Event>>,
    /// # ) -> Vec<Event> {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut tells) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 Action::Send(m) => synth.on_message(store, &Decoded::Message(m), now, &mut tells),
    /// #                 Action::Event(e) => heard.push(e),
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             if let responder::Action::Send(m) = action {
    /// #                 keyboard.on_message(&Decoded::Message(m), now, &mut asks);
    /// #             }
    /// #         }
    /// #     }
    /// #     heard
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # let local_on = ResourceName::from(Defined::LocalOn);
    /// assert_eq!(keyboard.deadline(), Some(Instant::from_micros(3_000_000)));
    /// talk(&mut keyboard, &mut synth, &mut store, out);
    /// // The answer arrived, so nothing is waiting.
    /// assert_eq!(keyboard.deadline(), None);
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        let waits = iter::once(self.phase.deadline())
            .chain(self.pending.iter().map(|pending| pending.wait))
            .fold(None, earlier);
        waits.into_iter().chain(self.reassembler.deadline()).min()
    }

    /// Ends every request that has waited too long, given the current time.
    ///
    /// Call it when [`deadline`](Self::deadline) is reached. Calling it early does nothing.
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
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci_pe::header::ResourceName;
    /// # use tutti_midi_ci_pe::transaction::{Event, Initiator, Inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<Action<Event>>,
    /// # ) -> Vec<Event> {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut tells) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 Action::Send(m) => synth.on_message(store, &Decoded::Message(m), now, &mut tells),
    /// #                 Action::Event(e) => heard.push(e),
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             if let responder::Action::Send(m) = action {
    /// #                 keyboard.on_message(&Decoded::Message(m), now, &mut asks);
    /// #             }
    /// #         }
    /// #     }
    /// #     heard
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # let local_on = ResourceName::from(Defined::LocalOn);
    /// talk(&mut keyboard, &mut synth, &mut store, out);
    /// let mut out = Vec::new();
    /// keyboard.send(Inquiry::Get(transaction::Get::new(local_on)), now, &mut out).unwrap();
    ///
    /// // The request is lost. Three seconds later it has failed.
    /// let mut expired = Vec::new();
    /// keyboard.on_timeout(Instant::from_micros(3_000_000), &mut expired);
    /// assert!(expired.iter().any(|a| matches!(
    ///     a,
    ///     Action::Event(Event::Reply { result: Err(transaction::TransactionError::TimedOut), .. })
    /// )));
    /// assert_eq!(keyboard.in_flight(), 0);
    /// ```
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        if self.phase.on_timeout(now) {
            out.extend([Action::Event(Event::Capabilities(Err(
                InquiryError::Timeout,
            )))]);
        }
        // A message whose next chunk is late: the reassembler dropped it.
        let mut expired = core::mem::take(&mut self.expired);
        self.reassembler.on_timeout(now, &mut expired);
        for expired in expired.drain(..) {
            out.extend([self.signal_action(expired.kind.transaction, expired.send)]);
            if expired.kind.reply
                && let Some(at) = self.find(expired.send.request_id(), expired.kind)
            {
                self.conclude(at, Err(TransactionError::TimedOut), out);
            }
        }
        while let Some(at) = self.pending.iter().position(|p| has_passed(p.wait, now)) {
            self.on_pending_timeout(at, now, out);
        }
    }

    fn on_pending_timeout(
        &mut self,
        at: usize,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let id = self.pending[at].id;
        let transaction = self.pending[at].work.transaction();
        // Under Flow Control a chunk with no ACK is sent again (§15.5).
        if let Work::Set {
            chunks,
            sent,
            flow: FlowControl::On,
            resends,
        } = &mut self.pending[at].work
            && *sent < chunks.len()
        {
            if *resends < MAX_RESENDS {
                *resends += 1;
                let chunk = chunks[*sent - 1].clone();
                self.pending[at].wait = now.checked_add(TIMEOUT);
                let action = self.send_chunk(MessageKind::SET_INQUIRY, chunk);
                out.extend([action]);
            } else {
                let signal = Signal::Terminate {
                    request_id: id,
                    ended_by: Role::Initiator,
                };
                out.extend([self.signal_action(transaction, signal)]);
                self.conclude(at, Err(TransactionError::TimedOut), out);
            }
            return;
        }
        let signal = Signal::TimeoutHasOccurred { request_id: id };
        out.extend([self.signal_action(transaction, signal)]);
        self.conclude(at, Err(TransactionError::TimedOut), out);
    }

    /// Handles one MIDI-CI message received from the other device.
    ///
    /// Messages from other devices, and undecoded ones, are ignored. What to do next is added to
    /// `out`.
    ///
    /// See the [type example](Initiator#examples), where `talk` feeds it.
    pub fn on_message(
        &mut self,
        decoded: &Decoded,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let Decoded::Message(message) = decoded else {
            return;
        };
        if !self.link.is_from_peer(message) || !self.link.is_addressed_to_this_device(message) {
            return;
        }
        match message {
            ci_message::Message::PropertyExchange(message) => match message {
                property_exchange::Message::CapabilitiesReply(reply) => {
                    self.phase = Handshake::Reply(reply.capabilities);
                    out.extend([Action::Event(Event::Capabilities(Ok(reply.capabilities)))]);
                }
                property_exchange::Message::Notify(notify) => self.on_notify(&notify.chunk, out),
                property_exchange::Message::CapabilitiesInquiry(_) => {}
                row => {
                    if let Some((kind, chunk)) = row.kind().zip(row.chunk()) {
                        self.on_chunk(kind, chunk.clone(), now, out);
                    }
                }
            },
            ci_message::Message::Management(management::Message::Ack(management::Ack {
                ack,
                ..
            })) => {
                if let Some((transaction, signal)) = Signal::from_ack(ack) {
                    self.on_signal(transaction, signal, now, out);
                }
            }
            ci_message::Message::Management(management::Message::Nak(management::Nak {
                nak,
                ..
            })) => {
                if nak.original_transaction_sub_id2 == CapabilitiesInquiry::SUB_ID_2 {
                    if self.phase.nak() {
                        out.extend([Action::Event(Event::Capabilities(Err(InquiryError::Nak(
                            nak.clone(),
                        ))))]);
                    }
                } else if let Some((transaction, signal)) = Signal::from_nak(nak) {
                    self.on_signal(transaction, signal, now, out);
                }
            }
            _ => {}
        }
    }

    /// The superseded Notify message (M2-101 §8.13, M2-103 §12): it names a
    /// transaction by Request ID alone, so it is read as it would be for any
    /// transaction of that ID, this Initiator's request or a Subscription message
    /// the peer is sending, and no NAK answers it.
    fn on_notify(&mut self, chunk: &Chunk, out: &mut impl Extend<Action<Event>>) {
        let id = chunk.request_id();
        let Some(status) = crate::status::notify_status(chunk) else {
            return;
        };
        let at = self.pending.iter().position(|p| p.id == id);
        match status {
            // As an ACK that asks to wait, with no period named: one more timeout.
            status::Code::TimeoutWait => {
                let Some(at) = at else { return };
                self.pending[at].wait = NOTIFY_WAIT.extended(self.pending[at].wait);
                let kind = self.pending[at].work.reply_kind();
                let key = self.stream(kind, id);
                self.reassembler.extend_timeout(key, NOTIFY_WAIT);
            }
            // As a NAK that terminates; the peer is the Responder.
            status::Code::TerminateInquiry => {
                let key = self.stream(MessageKind::SUBSCRIPTION_INQUIRY, id);
                self.reassembler.terminate(key);
                if let Some(at) = at {
                    self.conclude(at, Err(TransactionError::Terminated(Role::Responder)), out);
                }
            }
            // As a NAK that says a timeout occurred.
            status::Code::TimeoutHasOccurred => {
                let key = self.stream(MessageKind::SUBSCRIPTION_INQUIRY, id);
                self.reassembler.terminate(key);
                if let Some(at) = at {
                    let signal = Signal::TimeoutHasOccurred { request_id: id };
                    self.conclude(at, Err(TransactionError::Refused(signal)), out);
                }
            }
            // No other status is one a Notify carries (§12).
            status::Code::Ok
            | status::Code::Accepted
            | status::Code::ResourceCurrentlyUnavailable
            | status::Code::BadData
            | status::Code::TooManyRequests
            | status::Code::BadRequest
            | status::Code::Forbidden
            | status::Code::ResourceNotFound
            | status::Code::ResourceNotAllowed
            | status::Code::FlowControlNotSupported
            | status::Code::FlowControlRequired
            | status::Code::PayloadTooLarge
            | status::Code::UnsupportedMediaType
            | status::Code::InvalidVersionOfData
            | status::Code::InternalDeviceError => {}
        }
    }

    fn on_chunk(
        &mut self,
        kind: MessageKind,
        chunk: Chunk,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let id = chunk.request_id();
        let flow = if kind.reply {
            match self.find(id, kind) {
                Some(at) => self.pending[at].work.flow(),
                // A reply to nothing in flight: late, or never ours.
                None => return,
            }
        } else if kind == MessageKind::SUBSCRIPTION_INQUIRY {
            FlowControl::Off
        } else {
            // A Get or a Set inquiry is a Responder's to read.
            return;
        };
        match self
            .reassembler
            .push(self.link.peer, kind, chunk, flow, now)
        {
            Ok(chunk::Step::Pending { send }) => {
                if kind.reply && self.stop_if_too_large(id, kind, None, out) {
                    return;
                }
                out.extend(send.map(|s| self.signal_action(kind.transaction, s)));
                if let Some(at) = self.find(id, kind) {
                    self.pending[at].wait = now.checked_add(TIMEOUT);
                }
            }
            Ok(chunk::Step::Complete { message, send }) => {
                if kind.reply && self.stop_if_too_large(id, kind, Some(&message), out) {
                    return;
                }
                out.extend(send.map(|s| self.signal_action(kind.transaction, s)));
                if kind.reply {
                    self.on_reply(*message, out);
                } else {
                    self.on_subscription(*message, out);
                }
            }
            Ok(chunk::Step::Abandoned) => {
                if let Some(at) = self.find(id, kind) {
                    self.conclude(
                        at,
                        Err(TransactionError::Unreadable(ReplyError::Abandoned)),
                        out,
                    );
                }
            }
            Err(refused) => {
                out.extend(
                    refused
                        .send
                        .map(|s| self.signal_action(kind.transaction, s)),
                );
                if let Some(at) = self.find(id, kind) {
                    self.conclude(
                        at,
                        Err(TransactionError::Unreadable(ReplyError::Chunks(
                            refused.error,
                        ))),
                        out,
                    );
                }
            }
        }
    }

    /// Ends the Get at `id` when its reply is certain to be past the limit the
    /// request set, telling the Responder to stop. `whole` is the reply when it is
    /// complete. The size is judged from the bytes as sent, less what the encoding
    /// adds: zlib's inflation is not known before the body is decoded, so a
    /// `zlib+Mcoded7` reply is judged by the decoder's own limit.
    fn stop_if_too_large(
        &mut self,
        id: RequestId,
        kind: MessageKind,
        whole: Option<&chunk::DataSet>,
        out: &mut impl Extend<Action<Event>>,
    ) -> bool {
        let Some(at) = self.find(id, kind) else {
            return false;
        };
        let Work::Get {
            limit: Some(limit), ..
        } = self.pending[at].work
        else {
            return false;
        };
        let (header, sent) = match whole {
            Some(received) => (Some(&received.header), received.body.len()),
            None => match self.reassembler.incomplete(self.stream(kind, id)) {
                Some(kept) => (Some(kept.header), kept.data.len()),
                None => (None, 0),
            },
        };
        let encoding = match header {
            Some(header::Data::Reply(reply)) => reply.mutual_encoding.unwrap_or(Mutual::Ascii),
            _ => Mutual::Ascii,
        };
        let at_least = match encoding {
            Mutual::Ascii => sent,
            Mutual::Mcoded7 => eight_bit::decoded_so_far(sent),
            Mutual::ZlibMcoded7 => 0,
        };
        if at_least <= limit.get() {
            return false;
        }
        let signal = Signal::Terminate {
            request_id: id,
            ended_by: Role::Initiator,
        };
        if whole.is_none() {
            out.extend([self.signal_action(ci_property_exchange::Transaction::Get, signal)]);
        }
        self.conclude(at, Err(TransactionError::TooLarge(limit)), out);
        true
    }

    /// A reply whole: the request it answers ends.
    fn on_reply(&mut self, received: chunk::DataSet, out: &mut impl Extend<Action<Event>>) {
        let Some(at) = self.find(received.request_id, received.kind) else {
            return;
        };
        let result = self.reply_result(received);
        if let (
            Ok(response),
            Work::Subscribe {
                resource, res_id, ..
            },
        ) = (&result, &self.pending[at].work)
        {
            match &response.header.subscribe_id {
                Some(subscribe_id) => self.subscriptions.push((
                    subscribe_id.clone(),
                    Subscribed {
                        resource: resource.clone(),
                        res_id: res_id.clone(),
                    },
                )),
                None => {
                    self.conclude(
                        at,
                        Err(TransactionError::Unreadable(ReplyError::NoSubscribeId)),
                        out,
                    );
                    return;
                }
            }
        }
        self.conclude(at, result, out);
    }

    fn reply_result(&self, received: chunk::DataSet) -> Result<Reply, TransactionError> {
        let header::Data::Reply(header) = received.header else {
            return Err(ReplyError::NotAReply.into());
        };
        // No Reply carries a Notify code (§7.4.1): such a reply is malformed.
        let class = header.status.class();
        if class == status::Class::Notify {
            return Err(ReplyError::NotAReplyStatus(header.status).into());
        }
        let body = self
            .decode(header.mutual_encoding, &received.body)
            .map_err(ReplyError::from)?;
        let response = Reply { header, body };
        match class {
            status::Class::Success => Ok(response),
            status::Class::Redirection => Err(TransactionError::Retry(Box::new(response))),
            status::Class::ClientError | status::Class::ServerError => {
                Err(TransactionError::Failed(Box::new(response)))
            }
            status::Class::Notify => unreachable!("a Notify status is refused above"),
        }
    }

    fn decode(&self, encoding: Option<Mutual>, wire: &[u8]) -> Result<Vec<u8>, BodyError> {
        if wire.is_empty() {
            return Ok(Vec::new());
        }
        decode_body(
            encoding.unwrap_or(Mutual::Ascii),
            wire,
            self.settings.body_limit,
        )
    }

    /// A Subscription message of the Responder, whole: it is answered and given
    /// out (§11.2).
    fn on_subscription(&mut self, received: chunk::DataSet, out: &mut impl Extend<Action<Event>>) {
        let known = |this: &Self, id: &SubscribeId| {
            this.subscriptions.iter().position(|(kept, _)| kept == id)
        };
        let refusal = match &received.header {
            header::Data::Subscription(
                header::Subscription::Partial(update) | header::Subscription::Full(update),
            ) => match known(self, &update.subscribe_id) {
                Some(at) => {
                    let full = matches!(
                        &received.header,
                        header::Data::Subscription(header::Subscription::Full(_))
                    );
                    let data = self.decode(update.mutual_encoding, &received.body);
                    let resource = self.subscriptions[at].1.resource.clone();
                    let (subscribe_id, media_type) =
                        (update.subscribe_id.clone(), update.media_type.clone());
                    out.extend([Action::Event(Event::Subscription(if full {
                        Subscription::Full {
                            subscribe_id,
                            resource,
                            data,
                            media_type,
                        }
                    } else {
                        Subscription::Partial {
                            subscribe_id,
                            resource,
                            data,
                            media_type,
                        }
                    }))]);
                    None
                }
                None => Some("unknown subscription id"),
            },
            header::Data::Subscription(header::Subscription::Notify { subscribe_id, .. }) => {
                match known(self, subscribe_id) {
                    Some(at) => {
                        let resource = self.subscriptions[at].1.resource.clone();
                        out.extend([Action::Event(Event::Subscription(Subscription::Notify {
                            subscribe_id: subscribe_id.clone(),
                            resource,
                        }))]);
                        None
                    }
                    None => Some("unknown subscription id"),
                }
            }
            header::Data::Subscription(header::Subscription::End { subscribe_id, .. }) => {
                match known(self, subscribe_id) {
                    Some(at) => {
                        let (subscribe_id, sub) = self.subscriptions.remove(at);
                        out.extend([Action::Event(Event::Subscription(Subscription::End {
                            subscribe_id,
                            resource: sub.resource,
                        }))]);
                        None
                    }
                    None => Some("unknown subscription id"),
                }
            }
            _ => Some("not a subscription update"),
        };
        let mut reply = header::Reply::new(if refusal.is_some() {
            status::Code::BadRequest
        } else {
            status::Code::Ok
        });
        reply.message = refusal.and_then(header::Message::new);
        // The reply is a header and short: it fits the smallest receivable size, so
        // a split that fails would be a reply there is nothing to send.
        if let Ok(chunks) = split_message(
            received.request_id,
            &header::Data::Reply(reply),
            &[],
            self.settings.receivable_maximum_sysex_message_size,
        ) {
            for chunk in chunks {
                out.extend([self.send_chunk(MessageKind::SUBSCRIPTION_REPLY, chunk)]);
            }
        }
    }

    fn on_signal(
        &mut self,
        transaction: ci_property_exchange::Transaction,
        signal: Signal,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let id = signal.request_id();
        let Some(at) = self
            .pending
            .iter()
            .position(|p| p.id == id && p.work.transaction() == transaction)
        else {
            return;
        };
        match signal {
            Signal::TimeoutWait { wait, .. } => {
                self.pending[at].wait = wait.extended(self.pending[at].wait);
                let kind = self.pending[at].work.reply_kind();
                let key = self.stream(kind, id);
                self.reassembler.extend_timeout(key, wait);
            }
            Signal::SendNextChunks { chunk, .. } => self.on_send_next(at, chunk, now, out),
            Signal::ResendMostRecentChunk { .. } => self.on_resend(at, now, out),
            Signal::Terminate { ended_by: by, .. } => {
                self.conclude(at, Err(TransactionError::Terminated(by)), out);
            }
            Signal::OutOfSequence { .. }
            | Signal::Malformed { .. }
            | Signal::TimeoutHasOccurred { .. } => {
                self.conclude(at, Err(TransactionError::Refused(signal)), out)
            }
        }
    }

    /// The ACK that asks for the next chunk of a Set under Flow Control.
    fn on_send_next(
        &mut self,
        at: usize,
        acked: ChunkNumber,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let Work::Set {
            chunks,
            sent,
            flow: FlowControl::On,
            resends,
        } = &mut self.pending[at].work
        else {
            return;
        };
        // An ACK of an earlier chunk is a repeat; of the last, one nothing waits for.
        if usize::from(acked.get()) != *sent || *sent >= chunks.len() {
            return;
        }
        let chunk = chunks[*sent].clone();
        *sent += 1;
        *resends = 0;
        self.pending[at].wait = now.checked_add(TIMEOUT);
        let action = self.send_chunk(MessageKind::SET_INQUIRY, chunk);
        out.extend([action]);
    }

    /// The NAK that asks for the most recent chunk again (§15.4).
    fn on_resend(&mut self, at: usize, now: Instant, out: &mut impl Extend<Action<Event>>) {
        let id = self.pending[at].id;
        let Work::Set {
            chunks,
            sent,
            flow: FlowControl::On,
            resends,
        } = &mut self.pending[at].work
        else {
            return;
        };
        if *resends >= MAX_RESENDS {
            let signal = Signal::Terminate {
                request_id: id,
                ended_by: Role::Initiator,
            };
            out.extend([self.signal_action(ci_property_exchange::Transaction::Set, signal)]);
            self.conclude(at, Err(TransactionError::Terminated(Role::Initiator)), out);
            return;
        }
        *resends += 1;
        let chunk = chunks[*sent - 1].clone();
        self.pending[at].wait = now.checked_add(TIMEOUT);
        let action = self.send_chunk(MessageKind::SET_INQUIRY, chunk);
        out.extend([action]);
    }

    /// Ends the request at `at`: its ID is free and its reply, if half received,
    /// is dropped.
    /// The message of `kind` and Request ID `id` the peer sends.
    fn stream(&self, kind: MessageKind, id: RequestId) -> Key {
        Key {
            peer: self.link.peer,
            kind,
            request_id: id,
        }
    }

    fn conclude(
        &mut self,
        at: usize,
        result: Result<Reply, TransactionError>,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let pending = self.pending.remove(at);
        self.ids.release(pending.id);
        let key = self.stream(pending.work.reply_kind(), pending.id);
        self.reassembler.terminate(key);
        out.extend([Action::Event(Event::Reply {
            request_id: pending.id,
            result,
        })]);
    }

    fn find(&self, id: RequestId, reply_kind: MessageKind) -> Option<usize> {
        self.pending
            .iter()
            .position(|p| p.id == id && p.work.reply_kind() == reply_kind)
    }

    fn header(&self) -> Header {
        Header::new(self.link.own)
    }

    fn send_chunk(&self, kind: MessageKind, chunk: Chunk) -> Action<Event> {
        Action::Send(ci_message::Message::PropertyExchange(
            property_exchange::Message::from_kind(kind, self.header(), self.link.peer, chunk),
        ))
    }

    fn signal_action(
        &self,
        transaction: ci_property_exchange::Transaction,
        signal: Signal,
    ) -> Action<Event> {
        Action::Send(signal.message(transaction, self.header(), self.link.peer))
    }
}

#[cfg(test)]
mod tests;
