//! [`Initiator`]: the Initiator of Property Exchange speaking in
//! Resources (M2-103 §3.2, §8 to §11, §14), over [`transaction::Initiator`].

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

/// The most entries of a List Resource a walk gathers, so a peer that never
/// ends its list cannot make the walk grow without bound.
pub const MAX_LIST_ENTRIES: usize = 1 << 16;

/// Identifies one inquiry to a [`Initiator`]; it appears in the events that finish the inquiry.
/// It is not the Request ID of the spec, which is reused after a request ends (M2-103 §5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InquiryId(u64);

impl InquiryId {
    /// The number.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// An inquiry that cannot be made (M2-103 §8).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum InquiryError {
    /// The inquiry breaks a rule of the Resource or of its ResourceList entry.
    #[error(transparent)]
    Refused(#[from] inquiry::RefusedError),
    /// The transaction cannot be started.
    #[error(transparent)]
    Exchange(#[from] transaction::Error),
    /// The Subscription is not kept.
    #[error("no subscription {0}")]
    NoSubscription(SubscribeId),
}

/// A pagination that cannot be completed (M2-103 §8.6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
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

/// Why an inquiry did not end in the data wanted (M2-103 §8).
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The transaction did not end in a reply of success; the result holds the
    /// status and message of a reply that failed.
    #[error("the transaction did not end in a reply of success: {0:?}")]
    Peer(Box<TransactionError>),
    /// The Property Data is not JSON.
    #[error(transparent)]
    Json(#[from] JsonError),
    /// The Property Data is not the Resource's.
    #[error(transparent)]
    Data(#[from] property::Error),
    /// The pages of a list do not make one.
    #[error(transparent)]
    Pagination(#[from] PaginationError),
    /// A request the inquiry needed next could not be started.
    #[error(transparent)]
    Exchange(#[from] transaction::Error),
}

/// What an update of a Subscription did to the data kept (M2-103 §11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UpdateKind {
    /// The first Get after the Subscription started.
    Initial,
    /// A `full` update replaced the data.
    Full,
    /// A `partial` update was applied to the data.
    Partial,
    /// A Get made after a `notify`, or after an update that could not be used,
    /// replaced the data (M2-103 §11.2).
    Refreshed,
}

/// What the Initiator tells its caller happened (M2-103 §8).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// The peer's Capabilities arrived and the ResourceList is being got.
    Capabilities(Capabilities),
    /// The Capabilities exchange failed.
    CapabilitiesFailed(management::InquiryError),
    /// The ResourceList arrived. Calls are checked against it from now on.
    ResourceList(resource_list::List),
    /// The ResourceList could not be got.
    ResourceListFailed(Error),
    /// A Get, or a walk of a List Resource, ended.
    Get {
        /// The inquiry that was made.
        inquiry: InquiryId,
        /// What was got.
        target: inquiry::Target,
        /// The data, or why not.
        result: Result<property::Data, Error>,
    },
    /// A Set ended.
    Set {
        /// The inquiry that was made.
        inquiry: InquiryId,
        /// The Resource that was set.
        resource: resource::Resource,
        /// The status of the reply, 200 or 201, or why not.
        result: Result<status::Code, Error>,
        /// What the device made of a State it accepted: its new revision and time
        /// (M2-111 §3.3). `None` for a Resource that is not State, and for a Set
        /// that did not succeed.
        stamp: Option<StateStamp>,
    },
    /// A Subscription started and the Resource is being got.
    Subscribed {
        /// The inquiry that was made.
        inquiry: InquiryId,
        /// The Subscription this event is about.
        subscribe_id: SubscribeId,
        /// The Resource the Subscription is to.
        target: inquiry::Target,
    },
    /// A Subscription did not start.
    SubscribeFailed {
        /// The inquiry that was made.
        inquiry: InquiryId,
        /// The Resource the inquiry asked to subscribe to.
        target: inquiry::Target,
        /// Why the inquiry failed.
        failure: Error,
    },
    /// The Initiator ended a Subscription.
    Unsubscribed {
        /// The inquiry that was made.
        inquiry: InquiryId,
        /// The Subscription this event is about.
        subscribe_id: SubscribeId,
        /// The reply of the Responder, or why it did not come. The Subscription is
        /// over either way.
        result: Result<status::Code, Error>,
    },
    /// The data of a Subscription changed.
    Updated {
        /// The Subscription this event is about.
        subscribe_id: SubscribeId,
        /// The Resource the Subscription is to.
        target: inquiry::Target,
        /// The data now kept.
        data: property::Data,
        /// What changed it.
        how: UpdateKind,
    },
    /// The data of a Subscription could not be got after an update that could
    /// not be used, so what is kept is out of date.
    SyncFailed {
        /// The Subscription this event is about.
        subscribe_id: SubscribeId,
        /// Why the data could not be got.
        failure: Error,
    },
    /// The Responder ended a Subscription.
    SubscriptionEnded {
        /// The Subscription this event is about.
        subscribe_id: SubscribeId,
        /// The Resource the Subscription is to.
        target: inquiry::Target,
    },
}

/// What to do next with the result of an inquiry: a message to send to the peer, or an event for the application (M2-103 §5.1).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Action {
    /// Send this message to the peer.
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

/// Reads and writes the Resources of one remote device, and checks every request against the
/// device's ResourceList first.
///
/// It runs [`transaction::Initiator`]'s transactions and gives the Property Data typed:
///
/// - After the Capabilities Reply it gets the ResourceList on its own
///   (M2-103 §3.2), and checks every inquiry against the entry the peer gave the
///   Resource: Get, Set, Partial Set, Subscribe, `resId`, pagination, encoding
///   and Flow Control. Before the list arrives only the rules of the Resource
///   itself apply.
/// - [`get_list`](Self::get_list) walks a List Resource that paginates, page after
///   page, to the whole list.
/// - [`subscribe`](Self::subscribe) starts a Subscription and then holds the
///   data: it gets the Resource once, applies each `full` and `partial` update
///   to it, and gets it again after a `notify` or after an update it cannot
///   use (M2-103 §11.2). Each change is a [`Event::Updated`].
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
    /// Creates an initiator that talks to the device with MUID `peer`, from this device's MUID `own`.
    /// The first message to send, the Capabilities Inquiry, is added to `out`. `now` is the
    /// current time.
    ///
    /// # Examples
    ///
    /// See the [crate-level example](crate#examples).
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

    /// Keeps the `cacheTime`s of a Resource's requests apart, or as one
    /// (M2-103 §7.4.3); [`cache::Scope::PerRequest`] without this.
    #[must_use]
    pub fn cache_scope(mut self, scope: cache::Scope) -> Self {
        self.cache.set_scope(scope);
        self
    }

    /// The ResourceList of the peer, once it has come.
    #[must_use]
    pub fn resource_list(&self) -> Option<&resource_list::List> {
        self.list.as_ref()
    }

    /// Returns the underlying [`transaction::Initiator`], for reading the state of requests in progress.
    #[must_use]
    pub fn transactions(&self) -> &transaction::Initiator {
        &self.transactions
    }

    /// Returns the Subscriptions that are active and the data each one has received.
    pub fn subscriptions(
        &self,
    ) -> impl Iterator<Item = (&SubscribeId, &inquiry::Target, Option<&property::Data>)> {
        self.subs
            .iter()
            .map(|s| (&s.id, &s.target, s.data.as_ref()))
    }

    /// Asks for the peer's Capabilities again, which replace what it reported
    /// before and, once they arrive, the ResourceList.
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
    /// Returns the [`Instant`] by which [`on_timeout`](Self::on_timeout) must next be called, or `None`
    /// if no request is waiting. Measure it from the same origin as the `now` you pass in.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.transactions.deadline()
    }

    /// Handles a MIDI-CI message received from the device. Messages from other devices are ignored.
    /// Actions to take are added to `out`.
    pub fn on_message(&mut self, decoded: &Decoded, now: Instant, out: &mut impl Extend<Action>) {
        self.run_transaction(now, out, |pe, now, queue| {
            pe.on_message(decoded, now, queue)
        });
    }

    /// Handles the passing of time. Inquiry it when [`deadline`](Self::deadline) is reached, with the
    /// current time. It ends every request that has waited too long. Calling it early does nothing.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        self.run_transaction(now, out, transaction::Initiator::on_timeout);
    }
}

#[cfg(test)]
mod tests;
