//! [`ResourceResponder`]: the Responder of Property Exchange, serving the
//! Resources of a [`ResourceStore`] (M2-103 §5 to §12, §14, §15).

use std::borrow::Cow;
use tutti_midi_ci::property_exchange::Party;
use tutti_midi_ci::{management, property_exchange};

use crate::deadline::passed;
use web_time::Instant;

use tutti_units::Losses;

use crate::chunk::Key;
use crate::chunk::split_message;
use crate::chunk::{self, FlowControl, Reassembler, ReassemblyLimits};
use crate::data;
use crate::encoding::Mutual;
use crate::encoding::{BodyLimit, decode_body, encode_body};
use crate::fields;
use crate::header::SubscribeId;
use crate::header::{self, SetScope, UpdateCommand};
use crate::header::{JsonPointer, PartialError, PartialUpdate};
use crate::kind::{self, StandardResource};
use crate::request::{
    RequestRefusedError, ResourceGet, ResourceTarget, SetHeader, judging_entry, link_target,
};
use crate::resource::resource_list::ResourceEntry;
use crate::resource::state::{self, Arrival, RefusedAt, StateDevice, StateId, StateVerdict};
use crate::status;
use crate::status::{PE_TIMEOUT, Signal};
use crate::store::{ResourceStore, StoreError};
use tutti_midi_ci::RequestIds;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_ci::property_exchange::{Chunk, RequestId};
use tutti_midi_ci::{
    Decoded, Destination, MaxSysexSize, Muid, TimeoutWait, header::Header, message as ci_message,
};
use tutti_midi_ci::{SimultaneousRequests, property_exchange::Capabilities};

mod inquiry;
mod subscription;
mod transaction;

/// The most resends of a chunk, whether for a NAK or for the lack of an ACK,
/// before the transaction ends (M2-103 §15.5).
const MAX_RESENDS: u8 = 3;

/// The most changes a queued `partial` update holds before it falls back to a `full`
/// of the data as it is.
const MAX_QUEUED_CHANGES: usize = 64;

/// How many Subscriptions a Responder holds unless
/// [`max_subscriptions`](ResourceResponder::max_subscriptions) says otherwise.
pub const DEFAULT_MAX_SUBSCRIPTIONS: usize = 256;

/// What a Responder holds, fixed for the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResponderSettings {
    /// What this device reports in the Capabilities Reply: how many requests of
    /// the peer's it takes at once (M2-103 §5.3).
    pub capabilities: Capabilities,
    /// What the inquiries being received may buffer.
    pub reassembly: ReassemblyLimits,
    /// The most a decoded body may be.
    pub body_limit: BodyLimit,
}

/// What the Responder tells its caller happened.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ResponderEvent {
    /// An Initiator's Set changed the data, which the store holds now.
    Changed {
        /// The Initiator.
        peer: Muid,
        /// The Resource.
        target: ResourceTarget,
        /// How: a Set of the whole Property Data replaced it, a Partial Set changed a
        /// part of it.
        how: SetScope,
    },
    /// A Subscription started.
    Subscribed {
        /// The Initiator.
        peer: Muid,
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// The Resource.
        target: ResourceTarget,
    },
    /// A Subscription ended.
    Unsubscribed {
        /// The Initiator.
        peer: Muid,
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// Which device ended it.
        by: Party,
    },
    /// The device refused the body of a state an Initiator was setting.
    StateRefused {
        /// The Initiator.
        peer: Muid,
        /// The state.
        state_id: StateId,
        /// Whether the transfer was ended or the whole body answered.
        at: RefusedAt,
    },
    /// An inquiry for a Resource marked busy is held, and the Initiator was asked to
    /// wait (M2-103 §12.2.1). It is answered when the Resource is ready.
    Deferred {
        /// The Initiator.
        peer: Muid,
        /// The Resource.
        target: ResourceTarget,
    },
}

impl ResponderEvent {
    /// The Initiator the event is about.
    #[must_use]
    pub const fn peer(&self) -> Muid {
        match self {
            Self::Changed { peer, .. }
            | Self::Subscribed { peer, .. }
            | Self::Unsubscribed { peer, .. }
            | Self::StateRefused { peer, .. }
            | Self::Deferred { peer, .. } => *peer,
        }
    }
}

/// What the driver does next.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ResponderAction {
    /// Send this message to the peer.
    Send(ci_message::Message),
    /// Something happened.
    Event(ResponderEvent),
}

/// Data that cannot be published to the store and its Subscriptions.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum PublishError {
    /// The store refuses the data.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The data belongs to another Resource than the target.
    #[error("the data is of {data} and the target is {target}")]
    DataOfAnotherResource {
        /// The Resource of the data.
        data: kind::Resource,
        /// The target.
        target: kind::Resource,
    },
    /// The store holds no data to change.
    #[error("{0} has no data to change")]
    NoData(kind::Resource),
    /// A change cannot be made to the data.
    #[error(transparent)]
    Change(#[from] PartialError),
    /// The data to change is not JSON, or the changed data is not the Resource's.
    #[error(transparent)]
    Data(#[from] fields::DataError),
}

#[derive(Debug)]
struct Peer {
    muid: Muid,
    max_sysex: MaxSysexSize,
    /// How many Subscription messages the peer takes at once.
    takes: SimultaneousRequests,
    /// The Request IDs of the Subscription messages sent and not yet replied to.
    ids: RequestIds,
}

#[derive(Debug)]
struct Served {
    id: SubscribeId,
    peer: Muid,
    target: ResourceTarget,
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

/// An inquiry held while its Resource is busy.
#[derive(Debug)]
struct Deferred {
    received: chunk::Received,
    target: ResourceTarget,
    wait: TimeoutWait,
    /// When to ask the Initiator for more time if the Resource is still busy;
    /// `None` when that time is one the clock cannot represent: never.
    renew: Option<Instant>,
}

enum Answer {
    Reply(header::Reply, Vec<u8>),
    /// A reply to send under Flow Control.
    Streamed(header::Reply, Vec<u8>),
    Defer(ResourceTarget, TimeoutWait),
}

/// The Responder of Property Exchange: it serves the Resources of its store to
/// the Initiators it knows, and tells those that subscribed what changes.
///
/// Get, Set (Full and Partial) and Start and End Subscription are answered
/// with the statuses of M2-103 Table 15: 404 for a Resource or an entry the
/// store does not hold, 405 for a Get, Set or Subscribe the entry does not
/// allow, 400 for a request that breaks the rules of `resId` or pagination or
/// carries Property Data that is not the Resource's, 406 for Flow Control on
/// a Resource that does not declare it, 407 for a Set that needs it and does
/// not use it, and 415 for an encoding or a media type the entry does not list.
///
/// - **Flow Control** (§15): a Get of a Resource with `fcOnGet` is answered a chunk
///   at a time, each waiting for its ACK, with a NAK asking for a resend honoured
///   and a chunk with no ACK in 3 seconds sent again up to three times before a
///   Terminate NAK. A Set with `flowControl` is ACKed a chunk at a time.
/// - **Timeout Wait** (§12.2.1): [`mark_busy`](Self::mark_busy) says a Resource
///   cannot be answered yet; an inquiry for it is held, the Initiator is sent an
///   ACK that asks it to wait, and [`ready`](Self::ready) answers what was held. A
///   Timeout Wait ACK from an Initiator extends the time a Subscription message or
///   a Flow Control chunk waits.
/// - **Subscription messages** wait for the Initiator's count of simultaneous
///   requests (§5.3): one that cannot go is queued, per Subscription. A queued
///   `partial` takes later changes into it; when they cannot be merged, or are more
///   than 64 it becomes a `full` of the data as it is, or a
///   `notify` when that does not fit a chunk. Nothing is dropped, and the queue
///   holds one item for each Subscription.
///
/// A Responder knows an Initiator after [`accept`](Self::accept), with the
/// Receivable Maximum SysEx Message Size of its Discovery.
#[derive(Debug)]
pub struct ResourceResponder {
    own: Muid,
    settings: ResponderSettings,
    device: Option<Box<dyn StateDevice>>,
    peers: Vec<Peer>,
    reassembler: Reassembler,
    /// The messages the reassembler dropped in one `on_timeout`, kept to reuse its room.
    expired: Vec<chunk::Expired>,
    subs: Vec<Served>,
    outgoing: Vec<Outgoing>,
    queue: Vec<Queued>,
    streams: Vec<Stream>,
    busy: Vec<(ResourceTarget, TimeoutWait)>,
    deferred: Vec<Deferred>,
    next_sub: u32,
    max_subscriptions: usize,
    refused: Losses,
}

/// The status a request is answered with, and the explanation.
type Refusal = (status::Code, String);

fn refusal(status: status::Code, why: impl Into<String>) -> Refusal {
    (status, why.into())
}

/// The answer to an inquiry the rules of its Resource refuse, with the status of
/// M2-103 Table 15 for the rule it breaks.
fn refused(error: RequestRefusedError) -> Refusal {
    let status = match &error {
        RequestRefusedError::NotListed(_) => status::Code::NotFound,
        RequestRefusedError::CannotGet(_)
        | RequestRefusedError::CannotSet { .. }
        | RequestRefusedError::CannotSubscribe(_) => status::Code::NotAllowed,
        RequestRefusedError::FlowControlNotDeclared(_) => status::Code::FlowControlUnsupported,
        RequestRefusedError::EncodingNotDeclared { .. }
        | RequestRefusedError::MediaTypeNotDeclared { .. } => status::Code::UnsupportedMedia,
        // The Initiator's `ResourceSet::full` raises DataOfAnotherResource; a Set
        // the Responder reads is built from its own header and data.
        RequestRefusedError::ResIdRequired(_)
        | RequestRefusedError::ResIdUnused(_)
        | RequestRefusedError::NotPaginable(_)
        | RequestRefusedError::NotDeclaredPaginable(_)
        | RequestRefusedError::DataOfAnotherResource { .. } => status::Code::BadRequest,
    };
    refusal(status, error.to_string())
}

/// The Resource an inquiry names, and the entry that judges it: the store's, or
/// ResourceList's own.
fn judged<'s>(
    store: &'s ResourceStore,
    request: &header::Request,
) -> Result<(ResourceTarget, Cow<'s, ResourceEntry>), Refusal> {
    let resource = kind::Resource::from_name(&request.resource);
    let entry = judging_entry(store.entry(&resource), &resource).map_err(refused)?;
    let target = link_target(&resource, request.res_id.as_ref()).map_err(refused)?;
    Ok((target, entry))
}

/// The Get an inquiry asks for, with no Flow Control, and the entry that judges it.
fn resolve<'s>(
    store: &'s ResourceStore,
    request: &header::Request,
) -> Result<(ResourceGet, Cow<'s, ResourceEntry>), Refusal> {
    let (target, entry) = judged(store, request)?;
    let mut get =
        ResourceGet::new(target).encoded(request.mutual_encoding.unwrap_or(Mutual::Ascii));
    if let Some(page) = request.page {
        get = get.paged(page);
    }
    Ok((get, entry))
}

/// Whether one pointer is a proper prefix of the other, by tokens, so the order of
/// two changes decides the result.
pub(super) fn nested(a: &JsonPointer, b: &JsonPointer) -> bool {
    let (a, b): (Vec<String>, Vec<String>) = (a.tokens().collect(), b.tokens().collect());
    let short = a.len().min(b.len());
    a != b && a[..short] == b[..short]
}

/// The changes `old` then `new` make, as one change, or `None` when they cannot
/// be one: a pointer inside another, or too many.
pub(super) fn merged(old: &PartialUpdate, new: &PartialUpdate) -> Option<PartialUpdate> {
    let clash = old
        .iter()
        .any(|(a, _)| new.iter().any(|(b, _)| nested(a, b)));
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

impl ResourceResponder {
    /// A Responder with MUID `own`. It serves the [`ResourceStore`] each call is
    /// handed, and holds none.
    #[must_use]
    pub fn new(own: Muid, settings: ResponderSettings) -> Self {
        Self {
            own,
            settings,
            device: None,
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
            max_subscriptions: DEFAULT_MAX_SUBSCRIPTIONS,
            refused: Losses::ZERO,
        }
    }

    /// Holds at most `max` Subscriptions (a peer sets none of this: each Start
    /// adds one). A Start past it is answered `343` and counted
    /// ([`dropped`](Self::dropped)).
    #[must_use]
    pub fn max_subscriptions(mut self, max: usize) -> Self {
        self.max_subscriptions = max;
        self
    }

    /// The Subscription Starts refused because the Responder held
    /// [`max_subscriptions`](Self::max_subscriptions) already, each
    /// [lost](Losses::lost) once.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.refused
    }

    /// Gives the device a say over the states Initiators set: it judges each body
    /// as it comes and gives an accepted state its revision and time (M2-111
    /// §3.3). Without one every state is accepted with no stamp.
    #[must_use]
    pub fn state_device(mut self, device: Box<dyn StateDevice>) -> Self {
        self.device = Some(device);
        self
    }

    /// The Subscriptions that are active: the Subscription, its Initiator and
    /// its Resource.
    pub fn subscriptions(&self) -> impl Iterator<Item = (&SubscribeId, Muid, &ResourceTarget)> {
        self.subs.iter().map(|s| (&s.id, s.peer, &s.target))
    }

    /// How many Subscription messages wait for a Request ID of `peer`.
    #[must_use]
    pub fn queued(&self, peer: Muid) -> usize {
        self.queue.iter().filter(|q| q.peer == peer).count()
    }

    /// Serves `peer`, whose Discovery gave `max_sysex`. A peer already served keeps
    /// its Subscriptions and what waits for it: a repeated Discovery changes
    /// only its Receivable Maximum SysEx Message Size, and only an Invalidate
    /// MUID ends a Subscription without a message ([`forget`](Self::forget),
    /// M2-103 §11.5).
    pub fn accept(&mut self, peer: Muid, max_sysex: MaxSysexSize) {
        if let Some(served) = self.peers.iter_mut().find(|p| p.muid == peer) {
            served.max_sysex = max_sysex;
            return;
        }
        self.peers.push(Peer {
            muid: peer,
            max_sysex,
            takes: SimultaneousRequests::ONE,
            ids: RequestIds::default(),
        });
    }

    /// Whether `peer` is served.
    #[must_use]
    pub fn serves(&self, peer: Muid) -> bool {
        self.peer(peer).is_some()
    }

    /// Stops serving `peer` and drops its Subscriptions without a message: an
    /// Invalidate MUID ends them (M2-103 §11.5).
    pub fn forget(&mut self, peer: Muid) {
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

    /// Says that `target` cannot be answered yet. An inquiry for it is held and the
    /// Initiator is asked to wait `wait` more (M2-103 §12.2.1), as often as it takes,
    /// until [`ready`](Self::ready).
    pub fn mark_busy(&mut self, target: ResourceTarget, wait: TimeoutWait) {
        match self.busy.iter_mut().find(|(t, _)| *t == target) {
            Some((_, old)) => *old = wait,
            None => self.busy.push((target, wait)),
        }
    }

    /// Says that `target` can be answered, and answers the inquiries held for it.
    pub fn ready(
        &mut self,
        store: &mut ResourceStore,
        target: &ResourceTarget,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        self.busy.retain(|(t, _)| t != target);
        let (held, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.deferred)
            .into_iter()
            .partition(|d| d.target == *target);
        self.deferred = rest;
        for deferred in held {
            self.complete(store, deferred.received, now, out);
        }
    }

    /// When [`on_timeout`](Self::on_timeout) is next needed.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.outgoing
            .iter()
            .map(|o| o.wait)
            .chain(self.streams.iter().map(|s| s.wait))
            .flatten()
            .chain(self.deferred.iter().filter_map(|d| d.renew))
            .chain(self.reassembler.next_deadline())
            .min()
    }

    /// Time has passed: an inquiry whose next chunk is late is dropped and NAKed, a
    /// Subscription message nobody replied to is forgotten and the queue goes on, a
    /// Flow Control chunk with no ACK is sent again or the transaction ends, and
    /// an inquiry held for a busy Resource is given more time.
    pub fn on_timeout(
        &mut self,
        store: &mut ResourceStore,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        let mut expired = std::mem::take(&mut self.expired);
        self.reassembler.expire(now, &mut expired);
        for expired in expired.drain(..) {
            out.extend([self.signal(expired.peer, expired.kind, expired.send)]);
        }
        self.expired = expired;
        let (live, expired): (Vec<_>, Vec<_>) = std::mem::take(&mut self.outgoing)
            .into_iter()
            .partition(|o| !passed(o.wait, now));
        self.outgoing = live;
        for o in expired {
            self.release(o.peer, o.id);
            self.drain(store, o.peer, now, out);
        }
        self.streams_timed_out(now, out);
        for at in 0..self.deferred.len() {
            if passed(self.deferred[at].renew, now) {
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

    fn streams_timed_out(&mut self, now: Instant, out: &mut impl Extend<ResponderAction>) {
        let mut at = 0;
        while at < self.streams.len() {
            if !passed(self.streams[at].wait, now) {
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
                    by: Party::Responder,
                };
                out.extend([self.signal(s.peer, MessageKind::GET_INQUIRY, signal)]);
            }
        }
    }

    fn resend(&mut self, at: usize, now: Instant, out: &mut impl Extend<ResponderAction>) {
        let s = &mut self.streams[at];
        s.resends += 1;
        s.wait = now.checked_add(PE_TIMEOUT);
        let (peer, chunk) = (s.peer, s.chunks[s.sent - 1].clone());
        self.send_chunks(peer, MessageKind::GET_REPLY, vec![chunk], out);
    }

    /// A CI message of the connection's Group arrived.
    pub fn on_message(
        &mut self,
        store: &mut ResourceStore,
        decoded: &Decoded,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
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
                        peer.takes = inquiry.capabilities.requests;
                    }
                    out.extend([ResponderAction::Send(
                        ci_message::Message::PropertyExchange(
                            property_exchange::Message::CapabilitiesReply(
                                property_exchange::CapabilitiesReply {
                                    header: self.header(),
                                    destination: source,
                                    capabilities: self.settings.capabilities,
                                },
                            ),
                        ),
                    )]);
                    self.drain(store, source, now, out);
                }
                property_exchange::Message::CapabilitiesReply(_)
                | property_exchange::Message::Notify(_) => {}
                chunked => {
                    if let Some((kind, chunk)) = chunked.chunk() {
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
