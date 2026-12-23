//! [`Responder`]: the Responder of Property Exchange, serving the
//! Resources of a [`store::Store`] (M2-103 §5 to §12, §14, §15).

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

/// Settings for a [`Responder`] (M2-103 §5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Settings {
    /// What this device reports in the Capabilities Reply: how many requests of
    /// the peer's it takes at once (M2-103 §5.3).
    pub capabilities: Capabilities,
    /// What the inquiries being received may buffer.
    pub reassembly: ReassemblyLimits,
    /// The most a decoded body may be.
    pub body_limit: BodyLimit,
    /// The most Subscriptions kept at once. A request to subscribe past this is refused with status
    /// 343 and counted ([`losses`](Responder::losses)). The spec gives no limit.
    pub max_subscriptions: usize,
}

/// What the Responder tells its caller happened (M2-103 §10).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// An Initiator's Set changed the data, which the store holds now.
    Set {
        /// The Initiator.
        peer: Muid,
        /// The Resource.
        target: crate::inquiry::Target,
        /// How: a Set of the whole Property Data replaced it, a Partial Set changed a
        /// part of it.
        how: Change,
    },
    /// A Subscription started.
    Subscribed {
        /// The Initiator.
        peer: Muid,
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// The Resource.
        target: crate::inquiry::Target,
    },
    /// A Subscription ended.
    Unsubscribed {
        /// The Initiator.
        peer: Muid,
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// Which device ended it.
        ended_by: Role,
    },
    /// The device refused the body of a state an Initiator was setting.
    StateRefused {
        /// The Initiator.
        peer: Muid,
        /// The state.
        state_id: StateId,
        /// Whether the transfer was ended or the whole body answered.
        refused_at: RefusedAt,
    },
    /// An inquiry for a Resource marked busy is kept, and the Initiator was asked to
    /// wait (M2-103 §12.2.1). It is answered when the Resource is ready.
    TimeoutWait {
        /// The Initiator.
        peer: Muid,
        /// The Resource.
        target: crate::inquiry::Target,
    },
}

impl Event {
    /// The Initiator the event is about.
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

/// What to do next with the result of an inquiry: a message to send to the peer, or an event for the application (M2-103 §5.1).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Action {
    /// Send this message to the peer.
    Send(ci_message::Message),
    /// Something happened.
    Event(Event),
}

/// Data that cannot be published to the store and its Subscriptions (M2-103 §11).
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum PublishError {
    /// The store refuses the data.
    #[error(transparent)]
    Store(#[from] store::Error),
    /// The data belongs to another Resource than the target.
    #[error("the data is of {data} and the target is {target}")]
    WrongResource {
        /// The Resource of the data.
        data: resource::Resource,
        /// The target.
        target: resource::Resource,
    },
    /// The store holds no data to change.
    #[error("{0} has no data to change")]
    NoData(resource::Resource),
    /// A change cannot be made to the data.
    #[error(transparent)]
    Change(#[from] PartialError),
    /// The data to change is not JSON, or the changed data is not the Resource's.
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

/// Serves the Resources of a [`store::Store`] to the Initiators it knows, and tells those that
/// subscribed what changes. It sends and receives nothing itself: pass it each incoming message
/// and the current time, and send the messages it returns.
///
/// A Responder knows an Initiator after [`discovered`](Self::add_peer), with the Receivable Maximum
/// SysEx Message Size of its Discovery.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::property_exchange::SimultaneousRequests;
/// use tutti_midi_ci::property_exchange::Capabilities;
/// use tutti_midi_ci_pe::chunk::{BufferLimit, ReassemblyLimits, MessageLimit};
/// use tutti_midi_ci_pe::encoding::BodyLimit;
/// use tutti_midi_ci_pe::Responder;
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
/// let mut responder = Responder::new(Muid::new(1).unwrap(), settings);
/// responder.add_peer(Muid::new(2).unwrap(), ReceivableMaximumSysExMessageSize::new(512).unwrap());
/// assert_eq!(responder.queued(Muid::new(2).unwrap()), 0);
/// ```
///
/// # Replies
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
/// - **Timeout Wait** (§12.2.1): [`timeout_wait`](Self::begin_timeout_wait) says a Resource
///   cannot be answered yet; an inquiry for it is kept, the Initiator is sent an
///   ACK that asks it to wait, and [`end_timeout_wait`](Self::end_timeout_wait) answers what was kept. A
///   Timeout Wait ACK from an Initiator extends the time a Subscription message or
///   a Flow Control chunk waits.
/// - **Subscription messages** wait for the Initiator's count of simultaneous
///   requests (§5.3): one that cannot go is queued, per Subscription. A queued
///   `partial` takes later changes into it; when they cannot be merged, or are more
///   than 64 it becomes a `full` of the data as it is, or a
///   `notify` when that does not fit a chunk. Nothing is dropped, and the queue
///   holds one item for each Subscription.
#[derive(Debug)]
pub struct Responder {
    own: Muid,
    settings: Settings,
    device: Option<Box<dyn StateDevice>>,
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
    /// Creates a responder that answers as the device with MUID `own`. The [`store::Store`] holding
    /// the data is passed to each method, not kept here.
    #[must_use]
    pub fn new(own: Muid, settings: Settings) -> Self {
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
            refused: Losses::ZERO,
        }
    }

    /// Returns how many Subscription requests were refused because
    /// [`max_subscriptions`](Settings::max_subscriptions) was reached.
    #[must_use]
    pub fn losses(&self) -> Losses {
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
    pub fn subscriptions(
        &self,
    ) -> impl Iterator<Item = (&SubscribeId, Muid, &crate::inquiry::Target)> {
        self.subs.iter().map(|s| (&s.id, s.peer, &s.target))
    }

    /// Returns how many Subscription messages are waiting to be sent to `peer`.
    #[must_use]
    pub fn queued(&self, peer: Muid) -> usize {
        self.queue.iter().filter(|q| q.peer == peer).count()
    }

    /// Serves `peer`, whose Discovery gave `max_sysex`. A peer already known keeps
    /// its Subscriptions and what waits for it: a repeated Discovery changes
    /// only its Receivable Maximum SysEx Message Size, and only an Invalidate
    /// MUID ends a Subscription without a message ([`invalidate_muid`](Self::invalidate_muid),
    /// M2-103 §11.5).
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

    /// Whether `peer` is one the responder serves.
    #[must_use]
    pub fn is_discovered(&self, peer: Muid) -> bool {
        self.peer(peer).is_some()
    }

    /// Stops serving `peer` and drops its Subscriptions without a message: an
    /// Invalidate MUID ends them (M2-103 §11.5).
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

    /// Says that `target` cannot be answered yet. An inquiry for it is kept and the
    /// Initiator is asked to wait `wait` more (M2-103 §12.2.1), as often as it takes,
    /// until [`end_timeout_wait`](Self::end_timeout_wait).
    pub fn begin_timeout_wait(&mut self, target: crate::inquiry::Target, wait: timeout::Wait) {
        match self.busy.iter_mut().find(|(t, _)| *t == target) {
            Some((_, old)) => *old = wait,
            None => self.busy.push((target, wait)),
        }
    }

    /// Says that `target` can be answered, and answers the inquiries kept for it.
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

    /// Returns the [`Instant`] by which [`on_timeout`](Self::on_timeout) must next be called, or `None`
    /// if nothing is waiting. Measure it from the same origin as the `now` you pass in.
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
    /// an inquiry kept for a busy Resource is given more time.
    pub fn on_timeout(
        &mut self,
        store: &mut store::Store,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let mut expired = core::mem::take(&mut self.expired);
        self.reassembler.expire(now, &mut expired);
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

    /// Handles a MIDI-CI message received from the device. Messages from other devices are ignored.
    /// Actions to take are added to `out`.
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
