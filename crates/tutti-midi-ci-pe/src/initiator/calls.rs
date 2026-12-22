use super::*;
use crate::inquiry;
use alloc::vec::Vec;

impl Initiator {
    /// Starts `inquiry` as `operation`: the operation is kept before the actions that send it are mapped.
    pub(super) fn start(
        &mut self,
        inquiry: transaction::Inquiry,
        operation: Operation,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<(), transaction::Error> {
        let mut queue = core::mem::take(&mut self.queue);
        let started = self.transactions.send(inquiry, now, &mut queue);
        if let Ok(id) = started {
            self.operations.push((id, operation));
        }
        self.map(&mut queue, now, out);
        self.queue = queue;
        started.map(drop)
    }

    /// Requests the Property Data of a Resource from the peer. Returns an id that appears in the
    /// matching [`Event::Get`] once the reply arrives.
    ///
    /// # Caching
    ///
    /// If the `cacheTime` of an earlier reply to the same request (Resource, entry and page) has not
    /// run out at `now`, nothing is sent and the saved data is reported at once (M2-103 section 7.4.3).
    /// A Subscription update of the Resource drops what is saved for it, every page. A successful Set
    /// of it does too, which the spec does not ask for: the data saved is the data the Set replaced.
    ///
    /// # Errors
    ///
    /// [`InquiryError::Refused`] when the entry of the ResourceList does not allow
    /// the inquiry, and [`inquiry::RefusedError::NotPaginable`] for a page of a Resource
    /// that is no List Resource, entry or not; [`InquiryError::Exchange`] when it cannot be
    /// started.
    pub fn get(
        &mut self,
        get: &inquiry::Get,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        get.check_page_target()?;
        if let Some(entry) = self.entry(get.target().resource())? {
            get.check_get(&entry)?;
        }
        let inquiry = self.inquiry_id();
        self.cache.prune(now);
        if let Some(cached) = self.cache.fresh(get.target(), get.page(), now) {
            let got = event(Event::Get {
                inquiry,
                target: get.target().clone(),
                result: Ok(cached.data.clone()),
            });
            out.extend([got]);
            return Ok(inquiry);
        }
        let operation = Operation::Get {
            inquiry,
            target: get.target().clone(),
            page: get.page(),
            drops: self.cache.drops(),
        };
        self.start(transaction::Inquiry::Get(pe_get(get)), operation, now, out)?;
        Ok(inquiry)
    }

    /// Gets the whole of a List Resource: page by page, of `page_size` entries,
    /// when the entry declares `canPaginate`, and in one Get otherwise.
    ///
    /// The walk asks for offset 0, then for the offset after the entries it has,
    /// until it has `totalCount` of them. A reply with no `totalCount`, or an
    /// empty page before the end, fails the inquiry. Each page is a request of
    /// [`get`](Self::get)'s cache: a page kept at `now` is not requested for again, and
    /// a page that came with a `cacheTime` is kept for it (§7.4.3).
    ///
    /// # Errors
    ///
    /// As for [`get`](Self::get), and [`inquiry::RefusedError::NotPaginable`] for a
    /// Resource that is no List Resource.
    pub fn get_list(
        &mut self,
        get: &inquiry::Get,
        page_size: NonZeroU32,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        if !get.target().resource().is_list() {
            return Err(
                inquiry::RefusedError::NotPaginable(get.target().resource().clone()).into(),
            );
        }
        let paginates = self
            .entry(get.target().resource())?
            .is_some_and(|entry| entry.can_paginate());
        if !paginates {
            return self.get(get, now, out);
        }
        let page = header::Page {
            offset: 0,
            limit: page_size,
        };
        if let Some(entry) = self.entry(get.target().resource())? {
            get.clone().with_page(page).check_get(&entry)?;
        }
        let inquiry = self.inquiry_id();
        let walk = Walk {
            inquiry,
            target: get.target().clone(),
            encoding: get.encoding(),
            size: page_size,
            pages: Vec::new(),
            have: 0,
            requested: page,
            drops: 0,
        };
        self.cache.prune(now);
        self.walk_on(walk, now, out)?;
        Ok(inquiry)
    }

    /// Sends new Property Data for a Resource to the peer. Returns an id that appears in the matching
    /// [`Event::Set`] once the peer answers.
    ///
    /// # Errors
    ///
    /// As for [`get`](Self::get).
    pub fn set(
        &mut self,
        set: &inquiry::Set,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        let flow = match self.entry(set.target().resource())? {
            Some(entry) => {
                set.check(&entry)?;
                if entry.fc_on_set() {
                    FlowControl::On
                } else {
                    FlowControl::Off
                }
            }
            None => FlowControl::Off,
        };
        let (scope, media_type, body) = match set.body() {
            SetBody::Full(data) => {
                let (media_type, bytes) = data.to_wire();
                (Change::Full(()), media_type, bytes)
            }
            SetBody::Partial(update) => (Change::Partial(()), None, update.to_json().encode()),
        };
        let inquiry = self.inquiry_id();
        let operation = Operation::Set {
            inquiry,
            target: set.target().clone(),
        };
        let pe_set = transaction::Set {
            resource: set.target().resource().to_resource_name(),
            res_id: set.target().res_id().cloned(),
            scope,
            mutual_encoding: set.encoding(),
            flow_control: flow,
            media_type,
            body,
        };
        self.start(transaction::Inquiry::Set(pe_set), operation, now, out)?;
        Ok(inquiry)
    }

    /// Starts a Subscription to a Resource. When it has started the data is got
    /// and kept, and every change comes as [`Event::Updated`].
    ///
    /// # Errors
    ///
    /// As for [`get`](Self::get), including [`inquiry::RefusedError::NotPaginable`], and
    /// [`inquiry::RefusedError::CannotSubscribe`] for an entry that is not `canSubscribe`.
    pub fn subscribe(
        &mut self,
        get: &inquiry::Get,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        get.check_page_target()?;
        if let Some(entry) = self.entry(get.target().resource())? {
            get.check_subscribe(&entry)?;
        }
        let inquiry = self.inquiry_id();
        let operation = Operation::Subscribe {
            inquiry,
            target: get.target().clone(),
        };
        self.start(
            transaction::Inquiry::Subscribe(pe_get(get)),
            operation,
            now,
            out,
        )?;
        Ok(inquiry)
    }

    /// Ends a Subscription. It no longer holds data from this moment.
    ///
    /// # Errors
    ///
    /// [`InquiryError::NoSubscription`] for one that is not kept.
    pub fn unsubscribe(
        &mut self,
        id: &SubscribeId,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        let at = self
            .subs
            .iter()
            .position(|s| s.id == *id)
            .ok_or_else(|| InquiryError::NoSubscription(id.clone()))?;
        let inquiry = self.inquiry_id();
        let operation = Operation::Unsubscribe {
            inquiry,
            subscribe_id: id.clone(),
        };
        self.start(
            transaction::Inquiry::Unsubscribe(id.clone()),
            operation,
            now,
            out,
        )?;
        self.subs.remove(at);
        Ok(inquiry)
    }
}
