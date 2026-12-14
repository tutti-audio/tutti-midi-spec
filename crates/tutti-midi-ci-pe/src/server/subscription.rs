use super::*;
use crate::chunk::SplitError;

impl ResourceResponder {
    pub(super) fn subscription(
        &mut self,
        store: &mut ResourceStore,
        peer: Muid,
        subscription: &header::Subscription,
        out: &mut impl Extend<ResponderAction>,
    ) -> Result<Handled, Refusal> {
        match subscription {
            header::Subscription::Start(request) => {
                if request.page.is_some() {
                    return Err(refusal(
                        status::Code::BadRequest,
                        "a Subscription takes no page",
                    ));
                }
                let (get, entry) = resolve(store, request)?;
                get.check_subscribe(&entry).map_err(refused)?;
                let target = get.target().clone();
                let encoding = get.encoding();
                if let Some(wait) = self.busy_wait(&target) {
                    return Ok(Handled::Defer(target, wait));
                }
                self.data_of(store, &target)?;
                if self.subs.len() >= self.settings.max_subscriptions {
                    self.refused += Losses::lost(1);
                    return Err(refusal(
                        status::Code::TooManyRequests,
                        "too many Subscriptions",
                    ));
                }
                let id = self.new_subscribe_id();
                self.subs.push(Served {
                    id: id.clone(),
                    peer,
                    target: target.clone(),
                    encoding,
                });
                out.extend([ResponderAction::Event(ResponderEvent::Subscribed {
                    peer,
                    subscribe_id: id.clone(),
                    target,
                })]);
                let mut reply = header::Reply::new(status::Code::Ok);
                reply.subscribe_id = Some(id);
                Ok(Handled::Reply(reply, Vec::new()))
            }
            header::Subscription::End { subscribe_id, .. } => {
                let at = self
                    .subs
                    .iter()
                    .position(|s| s.id == *subscribe_id && s.peer == peer)
                    .ok_or_else(|| {
                        refusal(status::Code::ResourceNotFound, "no such subscription")
                    })?;
                self.subs.remove(at);
                self.queue
                    .retain(|q| !(q.peer == peer && q.sub == *subscribe_id));
                out.extend([ResponderAction::Event(ResponderEvent::Unsubscribed {
                    peer,
                    subscribe_id: subscribe_id.clone(),
                    by: Role::Initiator,
                })]);
                Ok(Handled::Reply(
                    header::Reply::new(status::Code::Ok),
                    Vec::new(),
                ))
            }
            header::Subscription::Partial(_)
            | header::Subscription::Full(_)
            | header::Subscription::Notify { .. } => Err(refusal(
                status::Code::BadRequest,
                "only a Responder sends an update",
            )),
        }
    }

    pub(super) fn new_subscribe_id(&mut self) -> SubscribeId {
        loop {
            let text = format!("s{}", self.next_sub % 10_000_000);
            self.next_sub = self.next_sub.wrapping_add(1);
            if let Some(id) = SubscribeId::new(&text)
                && self.subs.iter().all(|s| s.id != id)
            {
                return id;
            }
        }
    }

    /// A reply to a Subscription message of ours.
    pub(super) fn update_replied(
        &mut self,
        store: &mut ResourceStore,
        peer: Muid,
        id: RequestId,
        reply: &header::Reply,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        let Some(at) = self
            .outgoing
            .iter()
            .position(|o| o.peer == peer && o.id == id)
        else {
            return;
        };
        let sent = self.outgoing.remove(at);
        self.release(peer, id);
        // A failure ends the Subscription, which the spec lets the sender do in
        // place of a retry (M2-103 §11.2).
        if matches!(
            reply.status.class(),
            status::Class::ClientError | status::Class::ServerError
        ) {
            self.end_subscription(store, &sent.sub, now, out);
        }
        self.drain(store, peer, now, out);
    }

    /// Ends a Subscription, sending the End to its Initiator.
    pub fn end_subscription(
        &mut self,
        store: &mut ResourceStore,
        id: &SubscribeId,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        let Some(at) = self.subs.iter().position(|s| s.id == *id) else {
            return;
        };
        let sub = self.subs.remove(at);
        self.enqueue(sub.peer, &sub.id, Pending::End);
        self.drain(store, sub.peer, now, out);
        out.extend([ResponderAction::Event(ResponderEvent::Unsubscribed {
            peer: sub.peer,
            subscribe_id: sub.id,
            by: Role::Responder,
        })]);
    }

    /// Replaces the data of a Resource and tells its subscribers, with `full`
    /// when it fits one chunk and `notify` when it does not (M2-103 §11.1.1).
    ///
    /// # Errors
    ///
    /// [`PublishError`] when the store refuses the data or it is not the
    /// target's Resource.
    pub fn full(
        &mut self,
        store: &mut ResourceStore,
        target: &ResourceTarget,
        data: data::Property,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) -> Result<(), PublishError> {
        if data.resource() != *target.resource() {
            return Err(PublishError::WrongResource {
                data: data.resource(),
                target: target.resource().clone(),
            });
        }
        store.put(target.res_id().cloned(), data.clone())?;
        self.announce(store, target, Pending::Resync, now, out);
        Ok(())
    }

    /// Changes a part of the data of a Resource and tells its subscribers, with
    /// `partial` when it fits one chunk and `notify` when it does not.
    ///
    /// # Errors
    ///
    /// [`PublishError`] when there is no data, the change cannot be made or the
    /// changed data is not the Resource's.
    pub fn partial(
        &mut self,
        store: &mut ResourceStore,
        target: &ResourceTarget,
        update: PartialUpdate,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) -> Result<(), PublishError> {
        let data = self.changed(store, target, &update)?;
        store.put(target.res_id().cloned(), data)?;
        self.announce(store, target, Pending::Partial(update), now, out);
        Ok(())
    }

    /// Queues what the subscribers of `target` are to be told, and sends what the
    /// peers' counts of requests allow.
    pub(super) fn announce(
        &mut self,
        store: &mut ResourceStore,
        target: &ResourceTarget,
        what: Pending,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        let subs: Vec<(SubscribeId, Muid)> = self
            .subs
            .iter()
            .filter(|s| s.target == *target)
            .map(|s| (s.id.clone(), s.peer))
            .collect();
        for (id, peer) in subs {
            self.enqueue(peer, &id, what.clone());
            self.drain(store, peer, now, out);
        }
    }

    /// Adds `new` to what waits for the Subscription `sub`: it takes the place of
    /// older items, or folds into a queued `partial` (M2-103 §11.1.1).
    pub(super) fn enqueue(&mut self, peer: Muid, sub: &SubscribeId, new: Pending) {
        let Some(at) = self
            .queue
            .iter()
            .position(|q| q.peer == peer && q.sub == *sub)
        else {
            self.queue.push(Queued {
                peer,
                sub: sub.clone(),
                pending: new,
            });
            return;
        };
        let held = &mut self.queue[at].pending;
        *held = match (&*held, new) {
            (Pending::End, _) => Pending::End,
            (_, Pending::End) => Pending::End,
            (_, Pending::Resync) | (Pending::Resync, Pending::Partial(_)) => Pending::Resync,
            (Pending::Partial(old), Pending::Partial(new)) => {
                merged(old, &new).map_or(Pending::Resync, Pending::Partial)
            }
        };
    }

    /// Sends the queued Subscription messages of `peer` that its count of
    /// simultaneous requests has a place for, oldest first.
    pub(super) fn drain(
        &mut self,
        store: &mut ResourceStore,
        peer: Muid,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        while let Some(at) = self.queue.iter().position(|q| q.peer == peer) {
            let Some(id) = self
                .peers
                .iter_mut()
                .find(|p| p.muid == peer)
                .and_then(|p| p.ids.allocate(p.takes))
            else {
                return;
            };
            let Queued { sub, pending, .. } = self.queue.remove(at);
            self.send_pending(store, peer, id, &sub, pending, now, out);
        }
    }

    /// Gives `id` of `peer` back to its pool.
    pub(super) fn release(&mut self, peer: Muid, id: RequestId) {
        if let Some(p) = self.peers.iter_mut().find(|p| p.muid == peer) {
            p.ids.release(id);
        }
    }

    pub(super) fn send_pending(
        &mut self,
        store: &mut ResourceStore,
        peer: Muid,
        id: RequestId,
        sub: &SubscribeId,
        pending: Pending,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        let update = |change, encoding: Mutual, media_type| {
            let update = header::Update {
                subscribe_id: sub.clone(),
                mutual_encoding: (encoding != Mutual::Ascii).then_some(encoding),
                media_type,
                extra: Default::default(),
            };
            header::Data::Subscription(match change {
                Change::Full(()) => header::Subscription::Full(update),
                Change::Partial(()) => header::Subscription::Partial(update),
            })
        };
        let notify = || {
            header::Data::Subscription(header::Subscription::Notify {
                subscribe_id: sub.clone(),
                extra: Default::default(),
            })
        };
        let Some(max) = self.peer(peer).map(|p| p.max_sysex) else {
            return;
        };
        let split = |header: &header::Data, body: &[u8]| split_message(id, header, body, max);
        if pending == Pending::End {
            let header = header::Data::Subscription(header::Subscription::End {
                subscribe_id: sub.clone(),
                ended_by: Some(Role::Responder),
                extra: Default::default(),
            });
            if let Some(chunks) = self.sendable(peer, id, split(&header, &[])) {
                self.send_update(peer, id, sub, chunks, now, out);
            }
            return;
        }
        let Some((target, encoding)) = self
            .subs
            .iter()
            .find(|s| s.id == *sub && s.peer == peer)
            .map(|s| (s.target.clone(), s.encoding))
        else {
            self.release(peer, id);
            return;
        };
        let one_chunk = |header: &header::Data, body: &[u8]| {
            split(header, body).ok().filter(|chunks| chunks.len() == 1)
        };
        // The message, split under its Request ID: a `partial` as it was queued, a
        // `full` of the data as it is, and a `notify` when neither fits a chunk.
        let mut message: Option<Vec<Chunk>> = None;
        if let Pending::Partial(changes) = &pending {
            let header = update(Change::Partial(()), encoding, None);
            if let Ok(body) = encode_body(encoding, &changes.to_json().encode()) {
                message = one_chunk(&header, &body);
            }
        }
        let held = if message.is_none() {
            store.get(&target).cloned()
        } else {
            None
        };
        if let Some(data) = held {
            let (media_type, bytes) = data.to_wire();
            let header = update(Change::Full(()), encoding, media_type);
            if let Ok(body) = encode_body(encoding, &bytes) {
                message = one_chunk(&header, &body);
            }
        }
        let Some(chunks) = message.or_else(|| self.sendable(peer, id, split(&notify(), &[])))
        else {
            return;
        };
        self.send_update(peer, id, sub, chunks, now, out);
    }

    /// The chunks of a Subscription message `split` under `id`, which the
    /// caller took from the peer's pool.
    ///
    /// A message always splits: a body is encoded 7-bit before it gets here and
    /// carries at most one chunk of data (`full`, `partial`) or none (`notify`,
    /// `end`), and a header is a few tens of bytes against a receivable size of
    /// at least 128. One that did not would be a bug of this crate: it is not
    /// sent and its ID is given back.
    pub(super) fn sendable(
        &mut self,
        peer: Muid,
        id: RequestId,
        split: Result<Vec<Chunk>, SplitError>,
    ) -> Option<Vec<Chunk>> {
        let chunks = split.ok();
        debug_assert!(chunks.is_some(), "a Subscription message always splits");
        if chunks.is_none() {
            self.release(peer, id);
        }
        chunks
    }

    /// Sends the `chunks` of a Subscription message to `peer` under `id`.
    pub(super) fn send_update(
        &mut self,
        peer: Muid,
        id: RequestId,
        sub: &SubscribeId,
        chunks: Vec<Chunk>,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        self.outgoing.push(Outgoing {
            peer,
            id,
            sub: sub.clone(),
            wait: now.checked_add(TIMEOUT),
        });
        self.send_chunks(peer, MessageKind::SUBSCRIPTION_INQUIRY, chunks, out);
    }
}
