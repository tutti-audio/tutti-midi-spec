use super::*;

impl ResourceInitiator {
    /// Starts `inquiry` as `op`: the operation is held before the actions that send it are mapped.
    pub(super) fn start(
        &mut self,
        inquiry: exchange::Inquiry,
        op: Op,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) -> Result<(), exchange::Error> {
        let mut queue = std::mem::take(&mut self.queue);
        let started = self.pe.send(inquiry, now, &mut queue);
        if let Ok(id) = started {
            self.ops.push((id, op));
        }
        self.map(&mut queue, now, out);
        self.queue = queue;
        started.map(drop)
    }

    /// Requests the Property Data of a Resource from the peer. Returns an id that appears in the
    /// matching [`ResourceEvent::Get`] once the reply arrives.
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
    /// the inquiry, and [`RequestRefusedError::NotPaginable`] for a page of a Resource
    /// that is no List Resource, entry or not; [`InquiryError::Exchange`] when it cannot be
    /// started.
    pub fn get(
        &mut self,
        get: &ResourceGet,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) -> Result<InquiryId, InquiryError> {
        get.check_page_target()?;
        if let Some(entry) = self.entry(get.target().resource())? {
            get.check_get(&entry)?;
        }
        let inquiry = self.inquiry_id();
        self.cache.prune(now);
        if let Some(cached) = self.cache.fresh(get.target(), get.page(), now) {
            let got = event(ResourceEvent::Get {
                inquiry,
                target: get.target().clone(),
                result: Ok(cached.data.clone()),
            });
            out.extend([got]);
            return Ok(inquiry);
        }
        let op = Op::Get {
            inquiry,
            target: get.target().clone(),
            page: get.page(),
            drops: self.cache.drops(),
        };
        self.start(exchange::Inquiry::Get(pe_get(get)), op, now, out)?;
        Ok(inquiry)
    }

    /// Gets the whole of a List Resource: page by page, of `page_size` entries,
    /// when the entry declares `canPaginate`, and in one Get otherwise.
    ///
    /// The walk asks for offset 0, then for the offset after the entries it has,
    /// until it has `totalCount` of them. A reply with no `totalCount`, or an
    /// empty page before the end, fails the inquiry. Each page is a request of
    /// [`get`](Self::get)'s cache: a page held at `now` is not requested for again, and
    /// a page that came with a `cacheTime` is held for it (§7.4.3).
    ///
    /// # Errors
    ///
    /// As for [`get`](Self::get), and [`RequestRefusedError::NotPaginable`] for a
    /// Resource that is no List Resource.
    pub fn get_list(
        &mut self,
        get: &ResourceGet,
        page_size: NonZeroU32,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) -> Result<InquiryId, InquiryError> {
        if !get.target().resource().is_list() {
            return Err(RequestRefusedError::NotPaginable(get.target().resource().clone()).into());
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
    /// [`ResourceEvent::Set`] once the peer answers.
    ///
    /// # Errors
    ///
    /// As for [`get`](Self::get).
    pub fn set(
        &mut self,
        set: &ResourceSet,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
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
        let op = Op::Set {
            inquiry,
            target: set.target().clone(),
        };
        let pe_set = exchange::Set {
            resource: set.target().resource().to_resource_name(),
            res_id: set.target().res_id().cloned(),
            scope,
            mutual_encoding: set.encoding(),
            flow_control: flow,
            media_type,
            body,
        };
        self.start(exchange::Inquiry::Set(pe_set), op, now, out)?;
        Ok(inquiry)
    }

    /// Starts a Subscription to a Resource. When it has started the data is got
    /// and held, and every change comes as [`ResourceEvent::Updated`].
    ///
    /// # Errors
    ///
    /// As for [`get`](Self::get), including [`RequestRefusedError::NotPaginable`], and
    /// [`RequestRefusedError::CannotSubscribe`] for an entry that is not `canSubscribe`.
    pub fn subscribe(
        &mut self,
        get: &ResourceGet,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) -> Result<InquiryId, InquiryError> {
        get.check_page_target()?;
        if let Some(entry) = self.entry(get.target().resource())? {
            get.check_subscribe(&entry)?;
        }
        let inquiry = self.inquiry_id();
        let op = Op::Subscribe {
            inquiry,
            target: get.target().clone(),
        };
        self.start(exchange::Inquiry::Subscribe(pe_get(get)), op, now, out)?;
        Ok(inquiry)
    }

    /// Ends a Subscription. It no longer holds data from this moment.
    ///
    /// # Errors
    ///
    /// [`InquiryError::NoSubscription`] for one that is not held.
    pub fn unsubscribe(
        &mut self,
        id: &SubscribeId,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) -> Result<InquiryId, InquiryError> {
        let at = self
            .subs
            .iter()
            .position(|s| s.id == *id)
            .ok_or_else(|| InquiryError::NoSubscription(id.clone()))?;
        let inquiry = self.inquiry_id();
        let op = Op::Unsubscribe {
            inquiry,
            subscribe_id: id.clone(),
        };
        self.start(exchange::Inquiry::Unsubscribe(id.clone()), op, now, out)?;
        self.subs.remove(at);
        Ok(inquiry)
    }
}
