//! [`PeInitiator`]: the Initiator's side of Property Exchange with one discovered
//! peer (M2-101 §8, M2-103 §5, §9 to §12, §15).
//!
//! A pure state machine in the shape of [`ProfileInitiator`](tutti_midi_ci::ProfileInitiator):
//! every step returns the [`Action`]s to carry out, time is an [`Instant`]
//! argument, and nothing here reads a clock or sends a byte. The caller makes one
//! per peer whose Discovery Reply declared Property Exchange, with the Receivable
//! Maximum SysEx Message Size of that Reply, routes to it every decoded message of
//! the connection's Group, sends each [`Action::Send`], calls
//! [`on_timeout`](PeInitiator::on_timeout) at [`deadline`](PeInitiator::deadline),
//! and drops it when the peer is lost or the device's MUID changes: an Invalidate
//! MUID ends every Subscription without a message (M2-103 §11.5).
//!
//! # The rules
//!
//! - Capabilities (M2-101 §8.5, M2-103 §3.2): [`new`](PeInitiator::new) sends
//!   Inquiry: Property Exchange Capabilities, and nothing else may be asked before
//!   the Reply, which gives the number of requests the peer takes at once and the
//!   Property Exchange version it follows ([`PeEvent::Capabilities`]). A request
//!   before it is refused ([`PeError::CapabilitiesPending`]); a peer that does not
//!   answer within [`PE_TIMEOUT`] or refuses with a NAK is
//!   [`PeEvent::Capabilities`], and [`inquire_capabilities`](PeInitiator::inquire_capabilities)
//!   asks again.
//! - Request IDs (M2-103 §5.3): [`start`](PeInitiator::start) gives each request one of
//!   the 128 IDs, none in use for another request of this peer, and never more
//!   requests at once than the peer's count ([`PeError::TooManyRequests`]). The ID comes
//!   free when the request ends, by a reply, a NAK or a timeout; the next ID is the
//!   one after the last given, so an ID is reused as late as the pool allows.
//! - Get (M2-103 §9, §15.2): the Inquiry is one chunk of Header Data. The reply is
//!   reassembled, with an ACK for each chunk when the request asked for Flow
//!   Control, and its Property Data decoded in the `mutualEncoding` the reply names
//!   (ASCII when it names none, §6.1.6).
//! - Set (§10, §15.3): the Property Data is encoded, split to the peer's receivable
//!   size and sent. Under Flow Control each chunk waits for the ACK that asks for
//!   the next, and the last needs none, since the reply acknowledges it. A NAK that
//!   asks for the most recent chunk again (§15.4), or no ACK within [`PE_TIMEOUT`],
//!   sends that chunk again; the third repeat that fails ends the transaction with
//!   a Terminate NAK (§15.5).
//! - Subscribe (§11): Start is a Get-shaped inquiry; the reply names the Subscription
//!   Id, and the table ([`subscriptions`](PeInitiator::subscriptions)) maps it to the
//!   Resource. The Responder's Subscription messages are reassembled, answered with
//!   a Reply to Subscription (§11.2) and given out as a [`PeNotification`]; End by
//!   either device removes the entry.
//! - Time (§12.2): a reply, or the chunk after one, comes within [`PE_TIMEOUT`]
//!   (3 seconds); an ACK with Timeout Wait adds its wait to the time that is left
//!   (§12.2.1). A request that is not answered in time ends [`PeTransactionError::TimedOut`]
//!   and the Initiator sends the NAK that says so (§12.2.3). A time is over at its
//!   deadline: a message arriving at the instant is late.
//! - Notify (M2-101 §8.13, M2-103 §12): the superseded message, sub-ID#2 `0x3F`, still
//!   read for a peer that sends it. It names a transaction by Request ID alone, so it
//!   acts on the request with that ID and on a Subscription message of the peer's
//!   with it, and nothing is sent back. Status 144 ends the request
//!   ([`PeTransactionError::Terminated`], by the Responder) and drops the message; 408 ends it
//!   as the NAK of a timeout ([`PeTransactionError::Refused`]) and drops it; 100 holds it one more
//!   [`PE_TIMEOUT`], as a Timeout Wait whose period the message does not name. A
//!   Notify with another status, or for no request in flight, changes nothing.
//! - Status (§7.4.1, Table 15): a reply ends the request with its status, as
//!   `Ok` for 200 and 201, [`PeTransactionError::Retry`] for 341 to 343, which
//!   the table says to retry and this machine leaves to the caller, and
//!   [`PeTransactionError::Failed`] for 4xx and 5xx. A NAK with Terminate ends the request
//!   [`PeTransactionError::Terminated`] (§12.1).
//!
//! A message from another source, or not addressed to this device, changes nothing.
//! A chunk that could not be read never reaches the machine, and its request times
//! out.

use std::iter;
use tutti_midi_ci::{Action, InquiryError};
use tutti_midi_ci::{management, property_exchange};
use web_time::Instant;

use tutti_midi_ci::{
    ChunkNo, CiHeader, CiMessage, Decoded, MaxSysexSize, Muid, PeCapabilities, PeChunk,
    PeCiMessage, PeMessageKind, PeRequestId, PeTerminator, PeTransaction, RequestIds,
    SUB_ID2_PE_CAPABILITIES_INQUIRY, SimultaneousRequests, TimeoutWait,
};

use crate::chunk::{
    PeExpired, PeFlowControl, PeReassembler, PeReassemblyError, PeReassemblyLimits, PeReceived,
    PeStep, PeStreamKey, SplitError, split_message,
};
use crate::deadline::{passed as deadline_passed, sooner};
use crate::encoding::{BodyLimit, PeBodyError, PeEncoding, decode_body, encode_body};
use tutti_midi_ci::handshake::Handshake;
use crate::header::{
    MediaType, PeEndedBy, PeHeader, PeMessage, PePage, PeReply, PeRequest, PeSetScope,
    PeSubscription, PeUpdateCommand, ResourceId, ResourceName, SubscribeId,
};
use tutti_midi_ci::link::Link;
use crate::status::{PE_TIMEOUT, PeSignal, PeStatus, PeStatusClass};

/// The most times a chunk is sent again, whether for a NAK or for the lack of an
/// ACK, before the transaction ends (M2-103 §15.5: it fails after three).
const MAX_RESENDS: u8 = 3;

/// The extra time a Notify with the Timeout Wait status adds: the message names
/// no period, and one more [`PE_TIMEOUT`] keeps the transaction open as long as
/// a request that was waiting for the first (3 seconds, 30 tenths).
const NOTIFY_WAIT: TimeoutWait = TimeoutWait::new(30).unwrap();

/// What an Initiator holds, fixed for the peer it talks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PeSettings {
    /// What this device reports to the peer in the Capabilities Inquiry: how
    /// many requests of the peer's it takes at once (M2-103 §5.3).
    pub capabilities: PeCapabilities,
    /// The peer's Receivable Maximum SysEx Message Size, from its Discovery
    /// Reply: every chunk sent fits it (M2-101 §8.3).
    pub peer_max_sysex: MaxSysexSize,
    /// What the replies and Subscription messages being received may buffer.
    pub reassembly: PeReassemblyLimits,
    /// The most a decoded body may be: a few bytes of zlib inflate to a great
    /// many.
    pub body_limit: BodyLimit,
}

/// A Get inquiry, and the Start of a Subscription, which has the same header
/// (M2-103 §11.1).
#[derive(Clone, Debug, PartialEq)]
pub struct PeGet {
    /// The Resource.
    pub resource: ResourceName,
    /// The entry of the Resource, for one that has several (§8.5).
    pub res_id: Option<ResourceId>,
    /// The pagination of a List Resource (§8.6.2).
    pub page: Option<PePage>,
    /// The encoding wanted of the reply's Property Data. ASCII, which the header
    /// leaves out, is the default (§6.1.6).
    pub encoding: PeEncoding,
    /// Whether the reply is sent under Flow Control (§15.2).
    pub flow_control: PeFlowControl,
    /// The most the reply's Property Data may be: a reply that grows past it ends
    /// the request with [`PeTransactionError::TooLarge`], and the Responder is told to stop
    /// (§10.2). `None` for no limit of this request's own.
    pub reply_limit: Option<BodyLimit>,
}

impl PeGet {
    /// A request for `resource` with no other property: ASCII, one entry, no Flow
    /// Control.
    #[must_use]
    pub fn new(resource: ResourceName) -> Self {
        Self {
            resource,
            res_id: None,
            page: None,
            encoding: PeEncoding::Ascii,
            flow_control: PeFlowControl::Off,
            reply_limit: None,
        }
    }

    fn request(&self) -> PeRequest {
        let mut request = PeRequest::new(self.resource.clone());
        request.res_id = self.res_id.clone();
        request.page = self.page;
        request.mutual_encoding = (self.encoding != PeEncoding::Ascii).then_some(self.encoding);
        request.flow_control = self.flow_control;
        request
    }
}

/// A Set inquiry (M2-103 §10).
#[derive(Clone, Debug, PartialEq)]
pub struct PeSet {
    /// The Resource.
    pub resource: ResourceName,
    /// The entry of the Resource, for one that has several (§8.5).
    pub res_id: Option<ResourceId>,
    /// Whether it replaces the whole Property Data or is a Partial Set (§10.2).
    pub scope: PeSetScope,
    /// The encoding the Property Data is sent in.
    pub encoding: PeEncoding,
    /// Whether the chunks are sent under Flow Control (§15.3).
    pub flow_control: PeFlowControl,
    /// The media type of Property Data that is not JSON (§7.5).
    pub media_type: Option<MediaType>,
    /// The Property Data, before its encoding.
    pub body: Vec<u8>,
}

impl PeSet {
    /// A Full Set of `body` to `resource`, in ASCII, with no Flow Control.
    #[must_use]
    pub fn new(resource: ResourceName, body: Vec<u8>) -> Self {
        Self {
            resource,
            res_id: None,
            scope: PeSetScope::Full,
            encoding: PeEncoding::Ascii,
            flow_control: PeFlowControl::Off,
            media_type: None,
            body,
        }
    }

    fn request(&self) -> PeRequest {
        let mut request = PeRequest::new(self.resource.clone());
        request.res_id = self.res_id.clone();
        request.mutual_encoding = (self.encoding != PeEncoding::Ascii).then_some(self.encoding);
        request.flow_control = self.flow_control;
        request.set_scope = self.scope;
        request.media_type = self.media_type.clone();
        request
    }
}

/// What an app asks of the peer.
#[derive(Clone, Debug, PartialEq)]
pub enum PeCall {
    /// Inquiry: Get Property Data.
    Get(PeGet),
    /// Inquiry: Set Property Data.
    Set(PeSet),
    /// Start a Subscription to a Resource.
    Subscribe(PeGet),
    /// End a Subscription the table holds.
    Unsubscribe(SubscribeId),
}

/// A request that cannot be made.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PeError {
    /// The Capabilities Reply has not come: nothing may be asked before it
    /// (M2-103 §3.2).
    #[error("the peer's Property Exchange Capabilities are not known yet")]
    CapabilitiesPending,
    /// The Capabilities Inquiry timed out or was refused.
    #[error("the peer did not give its Property Exchange Capabilities")]
    CapabilitiesUnavailable,
    /// The peer's count of simultaneous requests are all in use (M2-103 §5.3).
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
    Body(#[from] PeBodyError),
    /// The Subscription is not in the table.
    #[error("no subscription {0}")]
    UnknownSubscription(SubscribeId),
}

/// The Property Exchange reply to a request: its status, its header and its
/// Property Data decoded.
#[derive(Clone, Debug, PartialEq)]
pub struct PeResponse {
    /// The Reply's Header Data.
    pub header: PeReply,
    /// The Property Data, decoded; empty for a reply that has none.
    pub body: Vec<u8>,
}

impl PeResponse {
    /// The status (§7.4.1).
    #[must_use]
    pub fn status(&self) -> PeStatus {
        self.header.status
    }
}

/// Why a reply could not be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PeReplyError {
    /// Its chunks were refused.
    #[error(transparent)]
    Chunks(#[from] PeReassemblyError),
    /// The sender abandoned the message with a final chunk numbered 0 (M2-101
    /// §8.3).
    #[error("the reply was abandoned by its sender")]
    Abandoned,
    /// The Header Data of the reply is not a Reply's.
    #[error("the Header Data is not a reply")]
    NotAReply,
    /// The status is one a Notify message uses (§7.4.1, §12), not a Reply.
    #[error("{0:?} is not a Reply status")]
    NotAReplyStatus(PeStatus),
    /// The Property Data does not decode in the encoding the reply names.
    #[error(transparent)]
    Body(#[from] PeBodyError),
    /// The reply that starts a Subscription is a success and names no Subscription
    /// Id (§11.1).
    #[error("the reply to Start Subscription has no subscribeId")]
    NoSubscribeId,
}

/// Why a request did not end in a usable reply: it ends in `Ok(`[`PeResponse`]`)` when the reply has a
/// success status, 200 or 201 (§7.4.1).
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum PeTransactionError {
    /// The reply has a status the spec says to retry, 341 to 343: the machine does
    /// not, and the caller decides.
    #[error("the Responder asks for a retry")]
    Retry(Box<PeResponse>),
    /// The reply has a status of a failure, 400 to 500.
    #[error("the Responder failed the request")]
    Failed(Box<PeResponse>),
    /// The peer ended the request with a NAK that terminates it (§12.1), or this
    /// Initiator did after a chunk it could not get acknowledged.
    #[error("the transaction was terminated by the {0:?}")]
    Terminated(PeTerminator),
    /// The reply's Property Data grew past the limit the request set, and this
    /// Initiator told the Responder to stop (§10.2).
    #[error("the reply is over the body limit")]
    TooLarge(BodyLimit),
    /// The peer ended the request with the NAK of a failure other than a
    /// terminate: out of sequence, malformed or a timeout.
    #[error("the Responder refused with {0:?}")]
    Refused(PeSignal),
    /// No reply came within the time (§12.2).
    #[error("no reply within the timeout")]
    TimedOut,
    /// What came cannot be used.
    #[error("the reply could not be read")]
    Unreadable(#[from] PeReplyError),
}

/// A Subscription the Initiator holds (M2-103 §11).
#[derive(Clone, Debug, PartialEq)]
pub struct PeSubscribed {
    /// The Resource.
    pub resource: ResourceName,
    /// The entry of the Resource.
    pub res_id: Option<ResourceId>,
}

/// What a Subscription update says.
///
/// The set is closed by M2-103 §11.1 (Table 39): an update is `full`, `partial` or
/// `notify`, and an update whose Property Data does not decode is the one reading of
/// those, so a `match` names every variant and a new one is a new spec.
#[derive(Clone, Debug, PartialEq)]
pub enum PeChange {
    /// `full`: the whole Property Data, decoded.
    Full(Vec<u8>),
    /// `partial`: a change to a subset, decoded, in the format of a Partial Set.
    Partial(Vec<u8>),
    /// `notify`: the Responder asks for a Get of the Resource.
    Notify,
    /// A `full` or `partial` whose Property Data does not decode. The reply was
    /// still a success, and the Initiator Gets the Resource to stay in step
    /// (§11.2).
    Unreadable(PeBodyError),
}

/// A message the Responder sent about a Subscription.
///
/// The set is closed by M2-103 §11.1 and §11.2: a Responder updates a Subscription
/// (`full`, `partial`, `notify`) or ends it (`end`), and sends nothing else about one.
#[derive(Clone, Debug, PartialEq)]
pub enum PeNotification {
    /// An update (§11.1).
    Changed {
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// Its Resource.
        resource: ResourceName,
        /// What changed.
        change: PeChange,
        /// The media type of Property Data that is not JSON (§7.5).
        media_type: Option<MediaType>,
    },
    /// The Responder ended the Subscription, which is no longer in the table.
    Ended {
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// Its Resource.
        resource: ResourceName,
    },
}

/// What the driver does next.
///
/// The actions of a machine are open as [`Action`] and
/// [`Action`] are: a driver forwards the ones it knows.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PeEvent {
    /// The Capabilities exchange ended: the peer's Capabilities arrived and requests may be
    /// made, the peer NAKed the Inquiry, or no Reply came within [`PE_TIMEOUT`].
    Capabilities(Result<PeCapabilities, InquiryError>),
    /// A request ended.
    Finished {
        /// Its Request ID, which [`start`](PeInitiator::start) returned and which
        /// may be given to another request now.
        request_id: PeRequestId,
        /// How it ended.
        result: Result<PeResponse, PeTransactionError>,
    },
    /// The Responder sent a Subscription message.
    Notification(PeNotification),
}

#[derive(Clone, Debug)]
enum Work {
    Get {
        flow: PeFlowControl,
        limit: Option<BodyLimit>,
    },
    Set {
        chunks: Vec<PeChunk>,
        /// How many chunks have been sent: the last is the one in flight.
        sent: usize,
        flow: PeFlowControl,
        resends: u8,
    },
    Subscribe {
        resource: ResourceName,
        res_id: Option<ResourceId>,
        flow: PeFlowControl,
    },
    Unsubscribe,
}

impl Work {
    fn transaction(&self) -> PeTransaction {
        match self {
            Self::Get { .. } => PeTransaction::Get,
            Self::Set { .. } => PeTransaction::Set,
            Self::Subscribe { .. } | Self::Unsubscribe => PeTransaction::Subscription,
        }
    }

    fn reply_kind(&self) -> PeMessageKind {
        PeMessageKind {
            transaction: self.transaction(),
            reply: true,
        }
    }

    fn flow(&self) -> PeFlowControl {
        match self {
            Self::Get { flow, .. } | Self::Subscribe { flow, .. } | Self::Set { flow, .. } => *flow,
            Self::Unsubscribe => PeFlowControl::Off,
        }
    }
}

#[derive(Clone, Debug)]
struct InFlight {
    id: PeRequestId,
    work: Work,
    wait: Option<Instant>,
}

/// The Initiator of Property Exchange with one peer.
#[derive(Debug)]
pub struct PeInitiator {
    link: Link,
    settings: PeSettings,
    /// The Capabilities Inquiry: waiting, or answered with what the peer reported.
    phase: Handshake<PeCapabilities>,
    ids: RequestIds,
    pending: Vec<InFlight>,
    reassembler: PeReassembler,
    /// The Subscription Ids the Responder may address, which decide how a
    /// Subscription message is answered; the typed target and the data of each are in
    /// the resource initiator's table.
    subscriptions: Vec<(SubscribeId, PeSubscribed)>,
    /// The messages the reassembler dropped in one `on_timeout`, kept to reuse its room.
    expired: Vec<PeExpired>,
}

impl PeInitiator {
    /// An Initiator for `peer`, from this device's MUID `own`, and, in `out`, the actions that
    /// start it at `now`: the Capabilities Inquiry.
    pub fn new(
        own: Muid,
        peer: Muid,
        settings: PeSettings,
        now: Instant,
        out: &mut impl Extend<Action<PeEvent>>,
    ) -> Self {
        let mut initiator = Self {
            link: Link { own, peer },
            settings,
            phase: Handshake::Unanswered,
            ids: RequestIds::default(),
            pending: Vec::new(),
            reassembler: PeReassembler::new(settings.reassembly),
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
    pub fn capabilities(&self) -> Option<&PeCapabilities> {
        self.phase.answer()
    }

    /// The Subscriptions that are active, with their Resources.
    pub fn subscriptions(&self) -> impl Iterator<Item = (&SubscribeId, &PeSubscribed)> {
        self.subscriptions.iter().map(|(id, sub)| (id, sub))
    }

    /// How many requests are in flight.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.pending.len()
    }

    /// Sends the Capabilities Inquiry again and waits for the Reply, which
    /// replaces what the peer reported before.
    pub fn inquire_capabilities(&mut self, now: Instant, out: &mut impl Extend<Action<PeEvent>>) {
        self.phase.ask(now, PE_TIMEOUT, ());
        out.extend([Action::Send(CiMessage::PropertyExchange(
            property_exchange::Message {
                header: self.header(),
                destination: self.link.peer,
                message: PeCiMessage::CapabilitiesInquiry(self.settings.capabilities),
            },
        ))]);
    }

    /// Makes a request. Returns its Request ID, which names it in
    /// [`PeEvent::Finished`]; the actions that send it go to `out`.
    ///
    /// # Errors
    ///
    /// [`PeError::CapabilitiesPending`] or [`PeError::CapabilitiesUnavailable`]
    /// before the peer's Capabilities are known, [`PeError::TooManyRequests`] when
    /// the peer's count of requests at once are in flight,
    /// [`PeError::UnknownSubscription`] for an End of a Subscription not in the
    /// table, and [`PeError::Split`] and [`PeError::Body`] for a message that
    /// cannot be sent to this peer. A refused request uses no Request ID.
    pub fn start(
        &mut self,
        call: PeCall,
        now: Instant,
        out: &mut impl Extend<Action<PeEvent>>,
    ) -> Result<PeRequestId, PeError> {
        let capabilities = match self.phase {
            Handshake::Answered(capabilities) => capabilities,
            Handshake::Asking { .. } => return Err(PeError::CapabilitiesPending),
            Handshake::Unanswered => return Err(PeError::CapabilitiesUnavailable),
        };
        let unsubscribed = match &call {
            PeCall::Unsubscribe(id) => Some(
                self.subscriptions
                    .iter()
                    .position(|(held, _)| held == id)
                    .ok_or_else(|| PeError::UnknownSubscription(id.clone()))?,
            ),
            _ => None,
        };
        let id = self
            .ids
            .allocate(capabilities.requests)
            .ok_or(PeError::TooManyRequests {
                limit: capabilities.requests,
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
        let kind = PeMessageKind {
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
            wait: now.checked_add(PE_TIMEOUT),
        });
        Ok(id)
    }

    /// The work of a call and the chunks of its inquiry to send now: all of them,
    /// or the first of a Set under Flow Control, whose work holds the rest.
    fn build(&self, id: PeRequestId, call: PeCall) -> Result<(Work, Vec<PeChunk>), PeError> {
        let split = |header: PeHeader, body: &[u8]| {
            split_message(id, &header, body, self.settings.peer_max_sysex)
        };
        Ok(match call {
            PeCall::Get(get) => (
                Work::Get {
                    flow: get.flow_control,
                    limit: get.reply_limit,
                },
                split(PeHeader::Request(get.request()), &[])?,
            ),
            PeCall::Set(set) => {
                let body = encode_body(set.encoding, &set.body)?;
                let chunks = split(PeHeader::Request(set.request()), &body)?;
                let sent = match set.flow_control {
                    PeFlowControl::On => 1,
                    PeFlowControl::Off => chunks.len(),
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
            PeCall::Subscribe(get) => (
                Work::Subscribe {
                    resource: get.resource.clone(),
                    res_id: get.res_id.clone(),
                    flow: get.flow_control,
                },
                split(
                    PeHeader::Subscription(PeSubscription::Start(get.request())),
                    &[],
                )?,
            ),
            PeCall::Unsubscribe(subscribe_id) => {
                let end = PeSubscription::End {
                    subscribe_id,
                    ended_by: Some(PeEndedBy::Initiator),
                    extra: Default::default(),
                };
                (Work::Unsubscribe, split(PeHeader::Subscription(end), &[])?)
            }
        })
    }

    /// When the Initiator next needs [`on_timeout`](Self::on_timeout), or `None`
    /// with nothing waiting.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        let waits = iter::once(self.phase.deadline())
            .chain(self.pending.iter().map(|pending| pending.wait))
            .fold(None, sooner);
        waits
            .into_iter()
            .chain(self.reassembler.next_deadline())
            .min()
    }

    /// Time has passed: everything whose wait is over ends. Calling it early is
    /// harmless.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action<PeEvent>>) {
        if self.phase.expire(now) {
            out.extend([Action::Event(PeEvent::Capabilities(Err(
                InquiryError::TimedOut,
            )))]);
        }
        // A message whose next chunk is late: the reassembler dropped it.
        let mut expired = std::mem::take(&mut self.expired);
        self.reassembler.expire(now, &mut expired);
        for expired in expired.drain(..) {
            out.extend([self.signal_action(expired.kind.transaction, expired.send)]);
            if expired.kind.reply
                && let Some(at) = self.find(expired.send.request_id(), expired.kind)
            {
                self.conclude(at, Err(PeTransactionError::TimedOut), out);
            }
        }
        while let Some(at) = self
            .pending
            .iter()
            .position(|p| deadline_passed(p.wait, now))
        {
            self.on_pending_timeout(at, now, out);
        }
    }

    fn on_pending_timeout(
        &mut self,
        at: usize,
        now: Instant,
        out: &mut impl Extend<Action<PeEvent>>,
    ) {
        let id = self.pending[at].id;
        let transaction = self.pending[at].work.transaction();
        // Under Flow Control a chunk with no ACK is sent again (§15.5).
        if let Work::Set {
            chunks,
            sent,
            flow: PeFlowControl::On,
            resends,
        } = &mut self.pending[at].work
            && *sent < chunks.len()
        {
            if *resends < MAX_RESENDS {
                *resends += 1;
                let chunk = chunks[*sent - 1].clone();
                self.pending[at].wait = now.checked_add(PE_TIMEOUT);
                let action = self.send_chunk(PeMessageKind::SET_INQUIRY, chunk);
                out.extend([action]);
            } else {
                let signal = PeSignal::Terminate {
                    request_id: id,
                    by: PeTerminator::Initiator,
                };
                out.extend([self.signal_action(transaction, signal)]);
                self.conclude(at, Err(PeTransactionError::TimedOut), out);
            }
            return;
        }
        let signal = PeSignal::TimedOut { request_id: id };
        out.extend([self.signal_action(transaction, signal)]);
        self.conclude(at, Err(PeTransactionError::TimedOut), out);
    }

    /// A CI message of the connection's Group arrived.
    pub fn on_message(
        &mut self,
        decoded: &Decoded,
        now: Instant,
        out: &mut impl Extend<Action<PeEvent>>,
    ) {
        let Decoded::Message(message) = decoded else {
            return;
        };
        if !self.link.is_from_peer(message) || !self.link.is_to_us(message) {
            return;
        }
        match message {
            CiMessage::PropertyExchange(property_exchange::Message { message, .. }) => {
                match message {
                    PeCiMessage::CapabilitiesReply(capabilities) => {
                        self.phase = Handshake::Answered(*capabilities);
                        out.extend([Action::Event(PeEvent::Capabilities(Ok(*capabilities)))]);
                    }
                    PeCiMessage::Chunk { kind, chunk } => {
                        self.on_chunk(*kind, chunk.clone(), now, out);
                    }
                    PeCiMessage::Notify(chunk) => self.on_notify(chunk, out),
                    PeCiMessage::CapabilitiesInquiry(_) => {}
                }
            }
            CiMessage::Management(management::Message::Ack(management::Ack { ack, .. })) => {
                if let Some((transaction, signal)) = PeSignal::from_ack(ack) {
                    self.on_signal(transaction, signal, now, out);
                }
            }
            CiMessage::Management(management::Message::Nak(management::Nak { nak, .. })) => {
                if nak.original_sub_id2 == SUB_ID2_PE_CAPABILITIES_INQUIRY {
                    if self.phase.refuse() {
                        out.extend([Action::Event(PeEvent::Capabilities(Err(
                            InquiryError::Refused(nak.clone()),
                        )))]);
                    }
                } else if let Some((transaction, signal)) = PeSignal::from_nak(nak) {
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
    fn on_notify(&mut self, chunk: &PeChunk, out: &mut impl Extend<Action<PeEvent>>) {
        let id = chunk.request_id();
        let Some(status) = crate::status::notified(chunk) else {
            return;
        };
        let at = self.pending.iter().position(|p| p.id == id);
        match status {
            // As an ACK that asks to wait, with no period named: one more timeout.
            PeStatus::TimeoutWait => {
                let Some(at) = at else { return };
                self.pending[at].wait = NOTIFY_WAIT.extended(self.pending[at].wait);
                let kind = self.pending[at].work.reply_kind();
                let key = self.stream(kind, id);
                self.reassembler.extend_timeout(key, NOTIFY_WAIT);
            }
            // As a NAK that terminates; the peer is the Responder.
            PeStatus::Terminate => {
                let key = self.stream(PeMessageKind::SUBSCRIPTION_INQUIRY, id);
                self.reassembler.terminate(key);
                if let Some(at) = at {
                    self.conclude(
                        at,
                        Err(PeTransactionError::Terminated(PeTerminator::Responder)),
                        out,
                    );
                }
            }
            // As a NAK that says a timeout occurred.
            PeStatus::TimedOut => {
                let key = self.stream(PeMessageKind::SUBSCRIPTION_INQUIRY, id);
                self.reassembler.terminate(key);
                if let Some(at) = at {
                    let signal = PeSignal::TimedOut { request_id: id };
                    self.conclude(at, Err(PeTransactionError::Refused(signal)), out);
                }
            }
            // No other status is one a Notify carries (§12).
            PeStatus::Ok
            | PeStatus::Accepted
            | PeStatus::Unavailable
            | PeStatus::BadData
            | PeStatus::TooManyRequests
            | PeStatus::BadRequest
            | PeStatus::Forbidden
            | PeStatus::NotFound
            | PeStatus::NotAllowed
            | PeStatus::FlowControlUnsupported
            | PeStatus::FlowControlRequired
            | PeStatus::PayloadTooLarge
            | PeStatus::UnsupportedMedia
            | PeStatus::InvalidVersion
            | PeStatus::InternalError => {}
        }
    }

    fn on_chunk(
        &mut self,
        kind: PeMessageKind,
        chunk: PeChunk,
        now: Instant,
        out: &mut impl Extend<Action<PeEvent>>,
    ) {
        let id = chunk.request_id();
        let flow = if kind.reply {
            match self.find(id, kind) {
                Some(at) => self.pending[at].work.flow(),
                // A reply to nothing in flight: late, or never ours.
                None => return,
            }
        } else if kind == PeMessageKind::SUBSCRIPTION_INQUIRY {
            PeFlowControl::Off
        } else {
            // A Get or a Set inquiry is a Responder's to read.
            return;
        };
        match self
            .reassembler
            .push(self.link.peer, kind, chunk, flow, now)
        {
            Ok(PeStep::Pending { send }) => {
                if kind.reply && self.stop_if_too_large(id, kind, None, out) {
                    return;
                }
                out.extend(send.map(|s| self.signal_action(kind.transaction, s)));
                if let Some(at) = self.find(id, kind) {
                    self.pending[at].wait = now.checked_add(PE_TIMEOUT);
                }
            }
            Ok(PeStep::Complete { message, send }) => {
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
            Ok(PeStep::Abandoned) => {
                if let Some(at) = self.find(id, kind) {
                    self.conclude(
                        at,
                        Err(PeTransactionError::Unreadable(PeReplyError::Abandoned)),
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
                        Err(PeTransactionError::Unreadable(PeReplyError::Chunks(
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
        id: PeRequestId,
        kind: PeMessageKind,
        whole: Option<&PeReceived>,
        out: &mut impl Extend<Action<PeEvent>>,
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
            None => match self.reassembler.held(self.stream(kind, id)) {
                Some(held) => (Some(held.header), held.data.len()),
                None => (None, 0),
            },
        };
        let encoding = match header {
            Some(PeHeader::Reply(reply)) => reply.mutual_encoding.unwrap_or(PeEncoding::Ascii),
            _ => PeEncoding::Ascii,
        };
        let at_least = match encoding {
            PeEncoding::Ascii => sent,
            PeEncoding::Mcoded7 => sent - sent.div_ceil(8),
            PeEncoding::ZlibMcoded7 => 0,
        };
        if at_least <= limit.get() {
            return false;
        }
        let signal = PeSignal::Terminate {
            request_id: id,
            by: PeTerminator::Initiator,
        };
        if whole.is_none() {
            out.extend([self.signal_action(PeTransaction::Get, signal)]);
        }
        self.conclude(at, Err(PeTransactionError::TooLarge(limit)), out);
        true
    }

    /// A reply whole: the request it answers ends.
    fn on_reply(&mut self, received: PeReceived, out: &mut impl Extend<Action<PeEvent>>) {
        let Some(at) = self.find(received.request_id, received.kind) else {
            return;
        };
        let outcome = self.reply_outcome(received);
        if let (
            Ok(response),
            Work::Subscribe {
                resource, res_id, ..
            },
        ) = (&outcome, &self.pending[at].work)
        {
            match &response.header.subscribe_id {
                Some(subscribe_id) => self.subscriptions.push((
                    subscribe_id.clone(),
                    PeSubscribed {
                        resource: resource.clone(),
                        res_id: res_id.clone(),
                    },
                )),
                None => {
                    self.conclude(
                        at,
                        Err(PeTransactionError::Unreadable(PeReplyError::NoSubscribeId)),
                        out,
                    );
                    return;
                }
            }
        }
        self.conclude(at, outcome, out);
    }

    fn reply_outcome(&self, received: PeReceived) -> Result<PeResponse, PeTransactionError> {
        let PeHeader::Reply(header) = received.header else {
            return Err(PeReplyError::NotAReply.into());
        };
        // No Reply carries a Notify code (§7.4.1): such a reply is malformed.
        let class = header.status.class();
        if class == PeStatusClass::Notify {
            return Err(PeReplyError::NotAReplyStatus(header.status).into());
        }
        let body = self
            .decode(header.mutual_encoding, &received.body)
            .map_err(PeReplyError::from)?;
        let response = PeResponse { header, body };
        match class {
            PeStatusClass::Success => Ok(response),
            PeStatusClass::Retry => Err(PeTransactionError::Retry(Box::new(response))),
            PeStatusClass::ClientError | PeStatusClass::ServerError => {
                Err(PeTransactionError::Failed(Box::new(response)))
            }
            PeStatusClass::Notify => unreachable!("a Notify status is refused above"),
        }
    }

    fn decode(&self, encoding: Option<PeEncoding>, wire: &[u8]) -> Result<Vec<u8>, PeBodyError> {
        if wire.is_empty() {
            return Ok(Vec::new());
        }
        decode_body(
            encoding.unwrap_or(PeEncoding::Ascii),
            wire,
            self.settings.body_limit,
        )
    }

    /// A Subscription message of the Responder, whole: it is answered and given
    /// out (§11.2).
    fn on_subscription(&mut self, received: PeReceived, out: &mut impl Extend<Action<PeEvent>>) {
        let known = |this: &Self, id: &SubscribeId| {
            this.subscriptions.iter().position(|(held, _)| held == id)
        };
        let refusal = match &received.header {
            PeHeader::Subscription(PeSubscription::Update {
                command,
                subscribe_id,
                mutual_encoding,
                media_type,
                ..
            }) => match known(self, subscribe_id) {
                Some(at) => {
                    let change = match command {
                        PeUpdateCommand::Notify => PeChange::Notify,
                        PeUpdateCommand::Full | PeUpdateCommand::Partial => {
                            match self.decode(*mutual_encoding, &received.body) {
                                Ok(body) if *command == PeUpdateCommand::Full => {
                                    PeChange::Full(body)
                                }
                                Ok(body) => PeChange::Partial(body),
                                Err(error) => PeChange::Unreadable(error),
                            }
                        }
                    };
                    let resource = self.subscriptions[at].1.resource.clone();
                    out.extend([Action::Event(PeEvent::Notification(
                        PeNotification::Changed {
                            subscribe_id: subscribe_id.clone(),
                            resource,
                            change,
                            media_type: media_type.clone(),
                        },
                    ))]);
                    None
                }
                None => Some("unknown subscription id"),
            },
            PeHeader::Subscription(PeSubscription::End { subscribe_id, .. }) => {
                match known(self, subscribe_id) {
                    Some(at) => {
                        let (subscribe_id, sub) = self.subscriptions.remove(at);
                        out.extend([Action::Event(PeEvent::Notification(
                            PeNotification::Ended {
                                subscribe_id,
                                resource: sub.resource,
                            },
                        ))]);
                        None
                    }
                    None => Some("unknown subscription id"),
                }
            }
            _ => Some("not a subscription update"),
        };
        let mut reply = PeReply::new(if refusal.is_some() {
            PeStatus::BadRequest
        } else {
            PeStatus::Ok
        });
        reply.message = refusal.and_then(PeMessage::new);
        // The reply is a header and short: it fits the smallest receivable size, so
        // a split that fails would be a reply there is nothing to send.
        if let Ok(chunks) = split_message(
            received.request_id,
            &PeHeader::Reply(reply),
            &[],
            self.settings.peer_max_sysex,
        ) {
            for chunk in chunks {
                out.extend([self.send_chunk(PeMessageKind::SUBSCRIPTION_REPLY, chunk)]);
            }
        }
    }

    fn on_signal(
        &mut self,
        transaction: PeTransaction,
        signal: PeSignal,
        now: Instant,
        out: &mut impl Extend<Action<PeEvent>>,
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
            PeSignal::TimeoutWait { wait, .. } => {
                self.pending[at].wait = wait.extended(self.pending[at].wait);
                let kind = self.pending[at].work.reply_kind();
                let key = self.stream(kind, id);
                self.reassembler.extend_timeout(key, wait);
            }
            PeSignal::SendNext { chunk, .. } => self.on_send_next(at, chunk, now, out),
            PeSignal::Resend { .. } => self.on_resend(at, now, out),
            PeSignal::Terminate { by, .. } => {
                self.conclude(at, Err(PeTransactionError::Terminated(by)), out);
            }
            PeSignal::OutOfSequence { .. }
            | PeSignal::Malformed { .. }
            | PeSignal::TimedOut { .. } => {
                self.conclude(at, Err(PeTransactionError::Refused(signal)), out)
            }
        }
    }

    /// The ACK that asks for the next chunk of a Set under Flow Control.
    fn on_send_next(
        &mut self,
        at: usize,
        acked: ChunkNo,
        now: Instant,
        out: &mut impl Extend<Action<PeEvent>>,
    ) {
        let Work::Set {
            chunks,
            sent,
            flow: PeFlowControl::On,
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
        self.pending[at].wait = now.checked_add(PE_TIMEOUT);
        let action = self.send_chunk(PeMessageKind::SET_INQUIRY, chunk);
        out.extend([action]);
    }

    /// The NAK that asks for the most recent chunk again (§15.4).
    fn on_resend(&mut self, at: usize, now: Instant, out: &mut impl Extend<Action<PeEvent>>) {
        let id = self.pending[at].id;
        let Work::Set {
            chunks,
            sent,
            flow: PeFlowControl::On,
            resends,
        } = &mut self.pending[at].work
        else {
            return;
        };
        if *resends >= MAX_RESENDS {
            let signal = PeSignal::Terminate {
                request_id: id,
                by: PeTerminator::Initiator,
            };
            out.extend([self.signal_action(PeTransaction::Set, signal)]);
            self.conclude(
                at,
                Err(PeTransactionError::Terminated(PeTerminator::Initiator)),
                out,
            );
            return;
        }
        *resends += 1;
        let chunk = chunks[*sent - 1].clone();
        self.pending[at].wait = now.checked_add(PE_TIMEOUT);
        let action = self.send_chunk(PeMessageKind::SET_INQUIRY, chunk);
        out.extend([action]);
    }

    /// Ends the request at `at`: its ID is free and its reply, if half received,
    /// is dropped.
    /// The message of `kind` and Request ID `id` the peer sends.
    fn stream(&self, kind: PeMessageKind, id: PeRequestId) -> PeStreamKey {
        PeStreamKey {
            peer: self.link.peer,
            kind,
            request_id: id,
        }
    }

    fn conclude(
        &mut self,
        at: usize,
        result: Result<PeResponse, PeTransactionError>,
        out: &mut impl Extend<Action<PeEvent>>,
    ) {
        let pending = self.pending.remove(at);
        self.ids.release(pending.id);
        let key = self.stream(pending.work.reply_kind(), pending.id);
        self.reassembler.terminate(key);
        out.extend([Action::Event(PeEvent::Finished {
            request_id: pending.id,
            result,
        })]);
    }

    fn find(&self, id: PeRequestId, reply_kind: PeMessageKind) -> Option<usize> {
        self.pending
            .iter()
            .position(|p| p.id == id && p.work.reply_kind() == reply_kind)
    }

    fn header(&self) -> CiHeader {
        CiHeader::new(self.link.own)
    }

    fn send_chunk(&self, kind: PeMessageKind, chunk: PeChunk) -> Action<PeEvent> {
        Action::Send(CiMessage::PropertyExchange(property_exchange::Message {
            header: self.header(),
            destination: self.link.peer,
            message: PeCiMessage::Chunk { kind, chunk },
        }))
    }

    fn signal_action(&self, transaction: PeTransaction, signal: PeSignal) -> Action<PeEvent> {
        Action::Send(signal.message(transaction, self.header(), self.link.peer))
    }
}

#[cfg(test)]
mod tests;
