//! [`ResourceInitiator`]: the Initiator of Property Exchange speaking in
//! Resources (M2-103 §3.2, §8 to §11, §14), over [`PeInitiator`].

use std::borrow::Cow;
use std::collections::VecDeque;
use std::num::NonZeroU32;
use web_time::Instant;

use crate::cache::{Cached, GetCache, PeCacheScope};
use crate::chunk::PeFlowControl;
use crate::data::PeData;
use crate::encoding::PeEncoding;
use crate::fields::PeDataError;
use crate::header::PartialUpdate;
use crate::header::PeSetScope;
use crate::header::{MediaType, SubscribeId};
use crate::header::{PeJson, PeJsonError};
use crate::header::{PePage, PeReply};
use crate::kind::{PeResource, StandardResource};
use crate::request::{
    RequestRefusedError, ResourceGet, ResourceSet, ResourceTarget, SetBody, judging_entry,
};
use crate::resource::resource_list::{PeResourceList, ResourceEntry};
use crate::resource::state::StateStamp;
use crate::status::PeStatus;
use crate::{
    PeCall, PeChange, PeError, PeEvent, PeGet, PeInitiator, PeNotification, PeResponse, PeSet,
    PeSettings, PeTransactionError,
};
use tutti_midi_ci::PeCapabilities;
use tutti_midi_ci::PeRequestId;
use tutti_midi_ci::{Action, InquiryError};
use tutti_midi_ci::{CiMessage, Decoded, Muid};

mod calls;
mod completion;

/// The most entries of a List Resource a walk gathers, so a peer that never
/// ends its list cannot make the walk grow without bound.
pub const MAX_LIST_ENTRIES: usize = 1 << 16;

/// Names a call of a [`ResourceInitiator`] in the events it ends with.
///
/// The call number counts from 0 in a `u64`, which no initiator exhausts, so two calls never
/// share an id. It is the initiator's own and no field of the specification, which names a
/// transaction with a 7-bit Request ID that is reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CallId(u64);

impl CallId {
    /// The number.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A call that cannot be made.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CallError {
    /// The inquiry breaks a rule of the Resource or of its ResourceList entry.
    #[error(transparent)]
    Refused(#[from] RequestRefusedError),
    /// The transaction cannot be started.
    #[error(transparent)]
    Pe(#[from] PeError),
    /// The Subscription is not held.
    #[error("no subscription {0}")]
    NoSubscription(SubscribeId),
}

/// A pagination that cannot be completed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PaginationError {
    /// A reply to a paginated Get has no `totalCount`, which the spec has it
    /// carry (M2-103 §8.6.2).
    #[error("the reply has no totalCount")]
    NoTotalCount,
    /// A page has no entry while fewer than `totalCount` have come.
    #[error("a page is empty with {have} of {total} entries")]
    EmptyPage {
        /// How many entries have come.
        have: usize,
        /// The `totalCount`.
        total: u32,
    },
    /// The list is longer than [`MAX_LIST_ENTRIES`].
    #[error("the list is longer than {MAX_LIST_ENTRIES} entries")]
    TooLong,
}

/// Why a call did not end in the data wanted.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceError {
    /// The transaction did not end in a reply of success; the outcome holds the
    /// status and message of a reply that failed.
    #[error("the transaction did not end in a reply of success: {0:?}")]
    Peer(Box<PeTransactionError>),
    /// The Property Data is not JSON.
    #[error(transparent)]
    Json(#[from] PeJsonError),
    /// The Property Data is not the Resource's.
    #[error(transparent)]
    Data(#[from] PeDataError),
    /// The pages of a list do not make one.
    #[error(transparent)]
    Pagination(#[from] PaginationError),
    /// A request the call needed next could not be started.
    #[error(transparent)]
    Request(#[from] PeError),
}

/// What an update of a Subscription did to the data held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UpdateKind {
    /// The first Get after the Subscription started.
    Seeded,
    /// A `full` update replaced the data.
    Full,
    /// A `partial` update was applied to the data.
    Partial,
    /// A Get made after a `notify`, or after an update that could not be used,
    /// replaced the data (M2-103 §11.2).
    Refreshed,
}

/// What the Initiator tells its caller happened.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ResourceEvent {
    /// The peer's Capabilities arrived and the ResourceList is being got.
    Ready(PeCapabilities),
    /// The Capabilities exchange failed.
    CapabilitiesFailed(InquiryError),
    /// The ResourceList arrived. Calls are checked against it from now on.
    ResourceList(PeResourceList),
    /// The ResourceList could not be got.
    ResourceListFailed(ResourceError),
    /// A Get, or a walk of a List Resource, ended.
    Got {
        /// The call.
        call: CallId,
        /// What was got.
        target: ResourceTarget,
        /// The data, or why not.
        result: Result<PeData, ResourceError>,
    },
    /// A Set ended.
    Set {
        /// The call.
        call: CallId,
        /// The Resource set.
        resource: PeResource,
        /// The status of the reply, 200 or 201, or why not.
        result: Result<PeStatus, ResourceError>,
        /// What the device made of a State it accepted: its new revision and time
        /// (M2-111 §3.3). `None` for a Resource that is not State, and for a Set
        /// that did not succeed.
        stamp: Option<StateStamp>,
    },
    /// A Subscription started and the Resource is being got.
    Subscribed {
        /// The call.
        call: CallId,
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// The Resource subscribed to.
        target: ResourceTarget,
    },
    /// A Subscription did not start.
    SubscribeFailed {
        /// The call.
        call: CallId,
        /// The Resource asked for.
        target: ResourceTarget,
        /// Why not.
        failure: ResourceError,
    },
    /// The Initiator ended a Subscription.
    Unsubscribed {
        /// The call.
        call: CallId,
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// The reply of the Responder, or why it did not come. The Subscription is
        /// over either way.
        result: Result<PeStatus, ResourceError>,
    },
    /// The data of a Subscription changed.
    Updated {
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// The Resource.
        target: ResourceTarget,
        /// The data now held.
        data: PeData,
        /// What changed it.
        how: UpdateKind,
    },
    /// The data of a Subscription could not be got after an update that could
    /// not be used, so what is held is out of date.
    SyncFailed {
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// Why.
        failure: ResourceError,
    },
    /// The Responder ended a Subscription.
    SubscriptionEnded {
        /// The Subscription.
        subscribe_id: SubscribeId,
        /// The Resource.
        target: ResourceTarget,
    },
}

/// What the driver does next.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ResourceAction {
    /// Send this message to the peer.
    Send(CiMessage),
    /// Something happened.
    Event(Box<ResourceEvent>),
}

fn event(event: ResourceEvent) -> ResourceAction {
    ResourceAction::Event(Box::new(event))
}

#[derive(Debug)]
struct Walk {
    call: CallId,
    target: ResourceTarget,
    encoding: PeEncoding,
    size: NonZeroU32,
    pages: Vec<PeJson>,
    have: usize,
    /// The page the request in flight asks for.
    asked: PePage,
    /// The cache's drop count when that request started.
    drops: u64,
}

/// What a page did to a walk.
enum Stepped {
    /// The walk needs the next page.
    More,
    /// The walk is over, with its list or its failure.
    Ended(Result<PeData, ResourceError>),
}

impl Walk {
    /// The page after the entries held.
    fn next_page(&self) -> PePage {
        PePage {
            offset: u32::try_from(self.have).unwrap_or(u32::MAX),
            limit: self.size,
        }
    }

    /// Takes a page of the walk, with the `totalCount` of its reply.
    fn step(&mut self, step: Result<(PeJson, u32), ResourceError>) -> Stepped {
        let (page, total) = match step {
            Ok(step) => step,
            Err(failure) => return Stepped::Ended(Err(failure)),
        };
        let items = page.as_array().map_or(0, <[PeJson]>::len);
        self.have += items;
        self.pages.push(page);
        let have = u32::try_from(self.have).unwrap_or(u32::MAX);
        if self.have > MAX_LIST_ENTRIES {
            return Stepped::Ended(Err(PaginationError::TooLong.into()));
        }
        if have >= total {
            let joined = PeData::decode_pages(self.target.resource(), &self.pages)
                .map_err(ResourceError::from);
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
enum Op {
    List,
    Get {
        call: CallId,
        target: ResourceTarget,
        page: Option<PePage>,
        /// The cache's drop count when the Get started.
        drops: u64,
    },
    Walk(Walk),
    Set {
        call: CallId,
        target: ResourceTarget,
    },
    Subscribe {
        call: CallId,
        target: ResourceTarget,
    },
    Unsubscribe {
        call: CallId,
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
    target: ResourceTarget,
    data: Option<PeData>,
}

/// The Initiator of Property Exchange with one peer, speaking in Resources.
///
/// It runs [`PeInitiator`]'s transactions and gives the Property Data typed:
///
/// - After the Capabilities Reply it gets the ResourceList on its own
///   (M2-103 §3.2), and checks every call against the entry the peer gave the
///   Resource: Get, Set, Partial Set, Subscribe, `resId`, pagination, encoding
///   and Flow Control. Before the list arrives only the rules of the Resource
///   itself apply.
/// - [`get_list`](Self::get_list) walks a List Resource that paginates, page after
///   page, to the whole list.
/// - [`subscribe`](Self::subscribe) starts a Subscription and then holds the
///   data: it gets the Resource once, applies each `full` and `partial` update
///   to it, and gets it again after a `notify` or after an update it cannot
///   use (M2-103 §11.2). Each change is a [`ResourceEvent::Updated`].
#[derive(Debug)]
pub struct ResourceInitiator {
    pe: PeInitiator,
    list: Option<PeResourceList>,
    ops: Vec<(PeRequestId, Op)>,
    /// The typed target and the data of each Subscription the transaction layer
    /// answers for: opened and ended at the same events as its table of Ids.
    subs: Vec<Sub>,
    cache: GetCache,
    next_call: u64,
    /// The transaction layer's actions of one call, kept to reuse its room.
    queue: VecDeque<Action<PeEvent>>,
}

impl ResourceInitiator {
    /// An Initiator for `peer`, from this device's MUID `own`, and, in `out`, the actions that
    /// start it at `now`: the Capabilities Inquiry.
    pub fn new(
        own: Muid,
        peer: Muid,
        settings: PeSettings,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) -> Self {
        let mut queue = VecDeque::new();
        let pe = PeInitiator::new(own, peer, settings, now, &mut queue);
        let mut this = Self {
            pe,
            queue: VecDeque::new(),
            list: None,
            ops: Vec::new(),
            subs: Vec::new(),
            cache: GetCache::default(),
            next_call: 0,
        };
        this.map(&mut queue, now, out);
        this
    }

    /// Keeps the `cacheTime`s of a Resource's requests apart, or as one
    /// (M2-103 §7.4.3); [`PeCacheScope::PerRequest`] without this.
    #[must_use]
    pub fn cache_scope(mut self, scope: PeCacheScope) -> Self {
        self.cache.set_scope(scope);
        self
    }

    /// The ResourceList of the peer, once it has come.
    #[must_use]
    pub fn resource_list(&self) -> Option<&PeResourceList> {
        self.list.as_ref()
    }

    /// The transaction layer, to read what it holds.
    #[must_use]
    pub fn transactions(&self) -> &PeInitiator {
        &self.pe
    }

    /// The Subscriptions held, with the data each has.
    pub fn subscriptions(
        &self,
    ) -> impl Iterator<Item = (&SubscribeId, &ResourceTarget, Option<&PeData>)> {
        self.subs
            .iter()
            .map(|s| (&s.id, &s.target, s.data.as_ref()))
    }

    /// Asks for the peer's Capabilities again, which replace what it reported
    /// before and, once they arrive, the ResourceList.
    pub fn inquire_capabilities(&mut self, now: Instant, out: &mut impl Extend<ResourceAction>) {
        self.through(now, out, PeInitiator::inquire_capabilities);
    }

    /// Runs `call` on the transaction layer and maps what it made, through the queue kept to
    /// reuse its room.
    fn through<R>(
        &mut self,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
        call: impl FnOnce(&mut PeInitiator, Instant, &mut VecDeque<Action<PeEvent>>) -> R,
    ) -> R {
        let mut queue = std::mem::take(&mut self.queue);
        let result = call(&mut self.pe, now, &mut queue);
        self.map(&mut queue, now, out);
        self.queue = queue;
        result
    }

    fn call_id(&mut self) -> CallId {
        let id = CallId(self.next_call);
        self.next_call += 1;
        id
    }

    /// The entry that judges an inquiry for `resource`: the list's, when the list
    /// is known, and ResourceList's own always.
    fn entry(
        &self,
        resource: &PeResource,
    ) -> Result<Option<Cow<'_, ResourceEntry>>, RequestRefusedError> {
        match &self.list {
            None if *resource != StandardResource::ResourceList => Ok(None),
            list => {
                judging_entry(list.as_ref().and_then(|l| l.entry(resource)), resource).map(Some)
            }
        }
    }
}

fn pe_get(get: &ResourceGet) -> PeGet {
    PeGet {
        resource: get.target().resource().name(),
        res_id: get.target().res_id().cloned(),
        page: get.page(),
        encoding: get.encoding(),
        flow_control: get.flow(),
        reply_limit: get.limit(),
    }
}

fn parse(response: &PeResponse) -> Result<PeJson, ResourceError> {
    Ok(PeJson::try_from(response.body.as_slice())?)
}

/// The data of a reply: JSON, or the bytes of its media type.
fn decode(resource: impl Into<PeResource>, response: &PeResponse) -> Result<PeData, ResourceError> {
    let data = match response.header.media_type.as_ref() {
        Some(media_type) => PeData::decode_bytes(resource, Some(media_type), &response.body)?,
        None => PeData::decode(resource, &parse(response)?)?,
    };
    match data {
        PeData::State(state) => Ok(PeData::State(state.read_header(&response.header.extra)?)),
        other => Ok(other),
    }
}

fn read_full(
    resource: &PeResource,
    media_type: Option<&MediaType>,
    bytes: &[u8],
) -> Option<PeData> {
    PeData::decode_bytes(resource, media_type, bytes).ok()
}

/// The data with the changes of a `partial` update made, when they can be.
fn apply_partial(held: &PeData, bytes: &[u8]) -> Option<PeData> {
    let update = PartialUpdate::try_from(&PeJson::try_from(bytes).ok()?).ok()?;
    let changed = update.apply(&held.to_json().ok()?).ok()?;
    PeData::decode(held.resource(), &changed).ok()
}

impl ResourceInitiator {
    /// When [`on_timeout`](Self::on_timeout) is next needed: `None` while nothing waits.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.pe.deadline()
    }

    /// A CI message of the connection's Group arrived: kept, or ignored when it is not this
    /// peer's.
    pub fn on_message(
        &mut self,
        decoded: &Decoded,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) {
        self.through(now, out, |pe, now, queue| {
            pe.on_message(decoded, now, queue)
        });
    }

    /// Time has passed: every wait that has run out ends as an action of its own. Calling it
    /// early is harmless: a wait that has not run out is kept.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<ResourceAction>) {
        self.through(now, out, PeInitiator::on_timeout);
    }
}

#[cfg(test)]
mod tests;
