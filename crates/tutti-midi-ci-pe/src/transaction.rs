//! [`Initiator`]: the Initiator's side of Property Exchange with one discovered
//! peer (M2-101 §8, M2-103 §5, §9 to §12, §15).
//!
//! Sends Property Exchange requests to one device and tracks the replies, like
//! [`profile_configuration::initiator::Initiator`](tutti_midi_ci::profile_configuration::initiator::Initiator) does for profiles.
//! It does not send messages or read a clock: you pass in what arrives and the current time as an
//! [`Instant`], and each method adds the [`Action`]s to carry out to `out`. You make one
//! per peer whose Discovery Reply declared Property Exchange, with the Receivable
//! Maximum SysEx Message Size of that Reply, routes to it every decoded message of
//! the connection's Group, sends each [`Action::Send`], calls
//! [`on_timeout`](Initiator::on_timeout) at [`deadline`](Initiator::deadline),
//! and drops it when the peer is lost or the device's MUID changes: an Invalidate
//! MUID ends every Subscription without a message (M2-103 §11.5).
//!
//! # Examples
//!
//! ```
//! use tutti_midi_ci::Action;
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci::Muid;
//! use tutti_midi_ci::property_exchange::SimultaneousRequests;
//! use tutti_midi_ci::property_exchange::Capabilities;
//! use tutti_midi_ci_pe::chunk::{BufferLimit, ReassemblyLimits, MessageLimit};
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
//! let initiator = Initiator::new(
//!     Muid::new(1).unwrap(),
//!     Muid::new(2).unwrap(),
//!     settings,
//!     Instant::from_micros(0),
//!     &mut out,
//! );
//! // The first action is the Capabilities Inquiry, to send to the peer.
//! assert!(matches!(out.as_slice(), [Action::Send(_)]));
//! assert!(initiator.deadline().is_some());
//! ```
//!
//! # Behaviour
//!
//! - Capabilities (M2-101 §8.5, M2-103 §3.2): [`new`](Initiator::new) sends
//!   Inquiry: Property Exchange Capabilities, and nothing else may be asked before
//!   the Reply, which gives the number of requests the peer takes at once and the
//!   Property Exchange version it follows ([`Event::Capabilities`]). A request
//!   before it is refused ([`Error::CapabilitiesPending`]); a peer that does not
//!   answer within [`TIMEOUT`], or that refuses with a NAK, is reported by an
//!   [`Event::Capabilities`] that says the exchange failed; call
//!   [`inquire_capabilities`](Initiator::inquire_capabilities) to ask again.
//! - Request IDs (M2-103 §5.3): [`send`](Initiator::send) gives each request one of
//!   the 128 IDs, none in use for another request of this peer, and never more
//!   requests at once than the peer's count ([`Error::TooManyRequests`]). The ID comes
//!   free when the request ends, by a reply, a NAK or a timeout; the next ID is the
//!   one after the last given, so an ID is reused as late as the pool allows.
//! - Get (M2-103 §9, §15.2): the Inquiry is one chunk of Header Data. The reply is
//!   reassembled, with an ACK for each chunk when the request asked for Flow
//!   Control, and its Property Data decoded in the `mutualEncoding` the reply names
//!   (ASCII when it names none, §6.1.6).
//! - Set (§10, §15.3): the Property Data is encoded, split to the peer's receivable
//!   size and sent. Under Flow Control each chunk waits for the ACK that asks for
//!   the next, and the last needs none, since the reply acknowledges it. A NAK that
//!   asks for the most recent chunk again (§15.4), or no ACK within [`TIMEOUT`],
//!   sends that chunk again; the third repeat that fails ends the transaction with
//!   a Terminate NAK (§15.5).
//! - Subscribe (§11): Start is a Get-shaped inquiry; the reply names the Subscription
//!   Id, and the table ([`subscriptions`](Initiator::subscriptions)) maps it to the
//!   Resource. The Responder's Subscription messages are reassembled, answered with
//!   a Reply to Subscription (§11.2) and given out as a [`Subscription`]; End by
//!   either device removes the entry.
//! - Time (§12.2): a reply, or the chunk after one, comes within [`TIMEOUT`]
//!   (3 seconds); an ACK with Timeout Wait adds its wait to the time that is left
//!   (§12.2.1). A request that is not answered in time ends [`TransactionError::TimedOut`]
//!   and the Initiator sends the NAK that says so (§12.2.3). A time is over at its
//!   deadline: a message arriving at the instant is late.
//! - Notify (M2-101 §8.13, M2-103 §12): the superseded message, sub-ID#2 `0x3F`, still
//!   read for a peer that sends it. It names a transaction by Request ID alone, so it
//!   acts on the request with that ID and on a Subscription message of the peer's
//!   with it, and nothing is sent back. Status 144 ends the request
//!   ([`TransactionError::Terminated`], by the Responder) and drops the message; 408 ends it
//!   as the NAK of a timeout ([`TransactionError::Refused`]) and drops it; 100 holds it one more
//!   [`TIMEOUT`], as a Timeout Wait whose period the message does not name. A
//!   Notify with another status, or for no request in flight, changes nothing.
//! - Status (§7.4.1, Table 15): a reply ends the request with its status, as
//!   `Ok` for 200 and 201, [`TransactionError::Retry`] for 341 to 343, which
//!   the table says to retry and the Initiator leaves to the caller, and
//!   [`TransactionError::Failed`] for 4xx and 5xx. A NAK with Terminate ends the request
//!   [`TransactionError::Terminated`] (§12.1).
//!
//! A message from another source, or not addressed to this device, changes nothing.
//! A chunk that could not be read never reaches the Initiator, and its request times
//! out.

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

/// Settings for an [`Initiator`] (M2-103 §5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Settings {
    /// What this device reports to the peer in the Capabilities Inquiry: how
    /// many requests of the peer's it takes at once (M2-103 §5.3).
    pub capabilities: Capabilities,
    /// The peer's Receivable Maximum SysEx Message Size, from its Discovery
    /// Reply: every chunk sent fits it (M2-101 §8.3).
    pub receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    /// What the replies and Subscription messages being received may buffer.
    pub reassembly: ReassemblyLimits,
    /// The most a decoded body may be: a few bytes of zlib inflate to a great
    /// many.
    pub body_limit: BodyLimit,
}

/// A Get inquiry, and the Start of a Subscription, which has the same header
/// (M2-103 §11.1).
#[derive(Clone, Debug, PartialEq)]
pub struct Get {
    /// The Resource that is asked for.
    pub resource: ResourceName,
    /// The entry of the Resource, for one that has several (§8.5).
    pub res_id: Option<ResourceId>,
    /// The pagination of a List Resource (§8.6.2).
    pub page: Option<header::Page>,
    /// The encoding wanted of the reply's Property Data. ASCII, which the header
    /// leaves out, is the default (§6.1.6).
    pub mutual_encoding: Mutual,
    /// Whether the reply is sent under Flow Control (§15.2).
    pub flow_control: FlowControl,
    /// The most the reply's Property Data may be: a reply that grows past it ends
    /// the request with [`TransactionError::TooLarge`], and the Responder is told to stop
    /// (§10.2). `None` for no limit of this request's own.
    pub body_limit: Option<BodyLimit>,
}

impl Get {
    /// Creates a request for `resource` with no other property: ASCII, one entry, no Flow Control.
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

/// A Set inquiry (M2-103 §10).
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    /// The Resource.
    pub resource: ResourceName,
    /// The entry of the Resource, for one that has several (§8.5).
    pub res_id: Option<ResourceId>,
    /// Whether it replaces the whole Property Data or is a Partial Set (§10.2).
    pub scope: Change,
    /// The encoding the Property Data is sent in.
    pub mutual_encoding: Mutual,
    /// Whether the chunks are sent under Flow Control (§15.3).
    pub flow_control: FlowControl,
    /// The media type of Property Data that is not JSON (§7.5).
    pub media_type: Option<MediaType>,
    /// The Property Data, before its encoding.
    pub body: Vec<u8>,
}

impl Set {
    /// Creates a Full Set of `body` to `resource`, in ASCII, with no Flow Control.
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

/// A request the application makes of the peer (M2-103 §5.1).
#[derive(Clone, Debug, PartialEq)]
pub enum Inquiry {
    /// Inquiry: Get Property Data.
    Get(Get),
    /// Inquiry: Set Property Data.
    Set(Set),
    /// Start a Subscription to a Resource.
    Subscribe(Get),
    /// End a Subscription the table holds.
    Unsubscribe(SubscribeId),
}

/// A request that cannot be made (M2-103 §5.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The Capabilities Reply has not come: nothing may be asked before it
    /// (M2-103 §3.2).
    #[error("the peer's Property Exchange Capabilities are not known yet")]
    CapabilitiesPending,
    /// The Capabilities Inquiry timed out or was refused.
    #[error("the peer did not give its Property Exchange Capabilities")]
    CapabilitiesUnavailable,
    /// The peer is already answering as many requests as it can handle at once (M2-103 §5.3).
    #[error("the peer takes {limit} requests at once and that many are in flight")]
    TooManyRequests {
        /// The count the peer reported.
        limit: SimultaneousRequests,
    },
    /// The message cannot be split into chunks.
    #[error(transparent)]
    Split(#[from] SplitError),
    /// The Property Data cannot be encoded.
    #[error(transparent)]
    Body(#[from] BodyError),
    /// The Subscription is not in the table.
    #[error("no subscription {0}")]
    UnknownSubscription(SubscribeId),
}

/// The Property Exchange reply to a request: its status, its header and its
/// Property Data decoded (M2-103 §5.1).
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// The Reply's Header Data.
    pub header: header::Reply,
    /// The Property Data, decoded; empty for a reply that has none.
    pub body: Vec<u8>,
}

impl Reply {
    /// The status (§7.4.1).
    #[must_use]
    pub fn status(&self) -> status::Code {
        self.header.status
    }
}

/// Why a reply could not be used (M2-103 §7.4).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ReplyError {
    /// Its chunks were refused.
    #[error(transparent)]
    Chunks(#[from] ReassemblyError),
    /// The sender abandoned the message with a final chunk numbered 0 (M2-101
    /// §8.3).
    #[error("the reply was abandoned by its sender")]
    Abandoned,
    /// The Header Data of the reply is not a Reply's.
    #[error("the Header Data is not a reply")]
    NotAReply,
    /// The status is one a Notify message uses (§7.4.1, §12), not a Reply.
    #[error("{0:?} is not a Reply status")]
    NotAReplyStatus(status::Code),
    /// The Property Data does not decode in the encoding the reply names.
    #[error(transparent)]
    Body(#[from] BodyError),
    /// The reply that starts a Subscription is a success and names no Subscription
    /// Id (§11.1).
    #[error("the reply to Start Subscription has no subscribeId")]
    NoSubscribeId,
}

/// Why a request did not end in a usable reply: it ends in `Ok(`[`Reply`]`)` when the reply has a
/// success status, 200 or 201 (§7.4.1).
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TransactionError {
    /// The reply has a status the spec says to retry, 341 to 343: the machine does
    /// not, and the caller decides.
    #[error("the Responder asks for a retry")]
    Retry(Box<Reply>),
    /// The reply has a status of a failure, 400 to 500.
    #[error("the Responder failed the request")]
    Failed(Box<Reply>),
    /// The peer ended the request with a NAK that terminates it (§12.1), or this
    /// Initiator did after a chunk it could not get acknowledged.
    #[error("the transaction was terminated by the {0:?}")]
    Terminated(Role),
    /// The reply's Property Data grew past the limit the request set, and this
    /// Initiator told the Responder to stop (§10.2).
    #[error("the reply is over the body limit")]
    TooLarge(BodyLimit),
    /// The peer ended the request with the NAK of a failure other than a
    /// terminate: out of sequence, malformed or a timeout.
    #[error("the Responder refused with {0:?}")]
    Refused(Signal),
    /// No reply came within the time (§12.2).
    #[error("no reply within the timeout")]
    TimedOut,
    /// The reply could not be understood; the [`ReplyError`] says why.
    #[error("the reply could not be read")]
    Unreadable(#[from] ReplyError),
}

/// A Subscription the Initiator holds (M2-103 §11).
#[derive(Clone, Debug, PartialEq)]
pub struct Subscribed {
    /// The Resource.
    pub resource: ResourceName,
    /// The entry of the Resource.
    pub res_id: Option<ResourceId>,
}

/// A Subscription message the Responder sent (M2-103 §11.1, Table 39).
///
/// The set is closed by Table 39 and §11.2: a Responder updates a Subscription with `partial` or
/// `full`, asks for a Get with `notify` or ends it with `end`, and sends nothing else about one.
#[derive(Clone, Debug, PartialEq)]
pub enum Subscription {
    /// `partial`: the Property Data changed in part; the data follows the format of a Partial
    /// Set.
    Partial {
        /// The Subscription this message belongs to.
        subscribe_id: SubscribeId,
        /// The Resource the Subscription is to.
        resource: ResourceName,
        /// The Property Data decoded, or why it did not decode. The reply was still a success,
        /// and the Initiator Gets the Resource to stay in step (§11.2).
        data: Result<Vec<u8>, BodyError>,
        /// The media type of Property Data that is not JSON (§7.5).
        media_type: Option<MediaType>,
    },
    /// `full`: the whole Property Data follows.
    Full {
        /// The Subscription this message belongs to.
        subscribe_id: SubscribeId,
        /// The Resource the Subscription is to.
        resource: ResourceName,
        /// The Property Data decoded, or why it did not decode (§11.2).
        data: Result<Vec<u8>, BodyError>,
        /// The media type of Property Data that is not JSON (§7.5).
        media_type: Option<MediaType>,
    },
    /// `notify`: the Responder asks for a Get of the Resource (§11.1).
    Notify {
        /// The Subscription this message belongs to.
        subscribe_id: SubscribeId,
        /// The Resource the Subscription is to.
        resource: ResourceName,
    },
    /// `end`: the Responder ended the Subscription, which is no longer in the table.
    End {
        /// The Subscription this message belongs to.
        subscribe_id: SubscribeId,
        /// The Resource the Subscription is to.
        resource: ResourceName,
    },
}

/// Something that happened to a request, a Subscription or the Capabilities exchange, for the
/// application to handle (M2-103 §5.1).
///
/// This is the event type of the [`Action`]s the [`Initiator`] returns; code that wraps the
/// Initiator passes on the events it does not handle itself.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// The Capabilities exchange ended: the peer's Capabilities arrived and requests may be
    /// made, the peer NAKed the Inquiry, or no Reply came within [`TIMEOUT`].
    Capabilities(Result<Capabilities, InquiryError>),
    /// The Reply to a request, or the end of it without one.
    Reply {
        /// Its Request ID, which [`send`](Initiator::send) returned and which
        /// may be given to another request now.
        request_id: RequestId,
        /// How it ended.
        result: Result<Reply, TransactionError>,
    },
    /// The Responder sent a Subscription message.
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

/// The Initiator of Property Exchange with one peer (M2-103 §5.1).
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
    /// Creates an initiator that talks to the device with MUID `peer`, from this device's MUID `own`.
    /// The first message to send, the Capabilities Inquiry, is added to `out`. `now` is the current time.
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

    /// The peer's MUID.
    #[must_use]
    pub fn peer(&self) -> Muid {
        self.link.peer
    }

    /// What the peer reported, once its Reply has come.
    #[must_use]
    pub fn capabilities(&self) -> Option<&Capabilities> {
        self.phase.reply()
    }

    /// The Subscriptions that are active, with their Resources.
    pub fn subscriptions(&self) -> impl Iterator<Item = (&SubscribeId, &Subscribed)> {
        self.subscriptions.iter().map(|(id, sub)| (id, sub))
    }

    /// How many requests are in flight.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.pending.len()
    }

    /// Sends the Capabilities Inquiry again and waits for the Reply, which
    /// replaces what the peer reported before.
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

    /// Makes a request. Returns its Request ID, which names it in
    /// [`Event::Reply`]; the actions that send it go to `out`.
    ///
    /// # Errors
    ///
    /// [`Error::CapabilitiesPending`] or [`Error::CapabilitiesUnavailable`]
    /// before the peer's Capabilities are known, [`Error::TooManyRequests`] when
    /// the peer's count of requests at once are in flight,
    /// [`Error::UnknownSubscription`] for an End of a Subscription not in the
    /// table, and [`Error::Split`] and [`Error::Body`] for a message that
    /// cannot be sent to this peer. A refused request uses no Request ID.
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

    /// Returns the [`Instant`] by which [`on_timeout`](Self::on_timeout) must next be called, or `None`
    /// if no request is waiting. Measure it from the same origin as the `now` you pass in.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        let waits = iter::once(self.phase.deadline())
            .chain(self.pending.iter().map(|pending| pending.wait))
            .fold(None, earlier);
        waits
            .into_iter()
            .chain(self.reassembler.next_deadline())
            .min()
    }

    /// Handles the passing of time. Inquiry it when [`deadline`](Self::deadline) is reached, with the
    /// current time. It ends every request that has waited too long. Calling it early does nothing.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        if self.phase.time_out(now) {
            out.extend([Action::Event(Event::Capabilities(Err(
                InquiryError::Timeout,
            )))]);
        }
        // A message whose next chunk is late: the reassembler dropped it.
        let mut expired = core::mem::take(&mut self.expired);
        self.reassembler.expire(now, &mut expired);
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

    /// Handles a MIDI-CI message received from the device. Messages from other devices are ignored.
    /// Actions to take are added to `out`.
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
