use super::*;
use crate::chunk::SplitError;
use crate::store;
use alloc::format;
use alloc::vec::Vec;

impl Responder {
    pub(super) fn subscription(
        &mut self,
        store: &mut store::Store,
        peer: Muid,
        subscription: &header::Subscription,
        out: &mut impl Extend<Action>,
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
                let id = self.next_subscribe_id();
                self.subs.push(Answered {
                    id: id.clone(),
                    peer,
                    target: target.clone(),
                    encoding,
                });
                out.extend([Action::Event(Event::Subscribed {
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
                out.extend([Action::Event(Event::Unsubscribed {
                    peer,
                    subscribe_id: subscribe_id.clone(),
                    ended_by: Role::Initiator,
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

    pub(super) fn next_subscribe_id(&mut self) -> SubscribeId {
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
        store: &mut store::Store,
        peer: Muid,
        id: RequestId,
        reply: &header::Reply,
        now: Instant,
        out: &mut impl Extend<Action>,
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

    /// Ends a Subscription from this side, and tells the subscriber.
    ///
    /// An unknown Id does nothing.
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
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let mut out = Vec::new();
    /// keyboard.subscribe(&inquiry::Get::new(local_on), now, &mut out).unwrap();
    /// talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// let id = synth.subscriptions().next().unwrap().0.clone();
    ///
    /// let mut tells = Vec::new();
    /// synth.end_subscription(&mut store, &id, now, &mut tells);
    /// let (heard, _) = talk(&mut keyboard, &mut synth, &mut store, Vec::new(), tells);
    /// assert!(matches!(&heard[..], [initiator::Event::SubscriptionEnded { .. }]));
    /// ```
    pub fn end_subscription(
        &mut self,
        store: &mut store::Store,
        id: &SubscribeId,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let Some(at) = self.subs.iter().position(|s| s.id == *id) else {
            return;
        };
        let sub = self.subs.remove(at);
        self.enqueue(sub.peer, &sub.id, Pending::End);
        self.drain(store, sub.peer, now, out);
        out.extend([Action::Event(Event::Unsubscribed {
            peer: sub.peer,
            subscribe_id: sub.id,
            ended_by: Role::Responder,
        })]);
    }

    /// Replaces the data of a Resource and tells its subscribers.
    ///
    /// They get the new data (`full`) if it fits one message, and a `notify` to read it if not
    /// (M2-103 §11.1.1).
    ///
    /// # Errors
    ///
    /// - [`PublishError::WrongResource`] if `data` belongs to a different Resource than `target`.
    /// - [`PublishError::Store`] if the store refuses it.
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
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let mut tells = Vec::new();
    /// synth.full(&mut store, &local_on, Data::LocalOn(false), now, &mut tells).unwrap();
    /// assert_eq!(store.get(&local_on), Some(&Data::LocalOn(false)));
    /// // No one has subscribed, so there is nothing to send.
    /// assert!(tells.is_empty());
    /// ```
    pub fn full(
        &mut self,
        store: &mut store::Store,
        target: &crate::inquiry::Target,
        data: property::Data,
        now: Instant,
        out: &mut impl Extend<Action>,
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

    /// Changes part of a Resource's data and tells its subscribers.
    ///
    /// They get the change (`partial`) if it fits one message, and a `notify` if not. Use
    /// [`full`](Self::full) to replace all of the data.
    ///
    /// # Errors
    ///
    /// - [`PublishError::NoData`] if the store holds nothing for `target`.
    /// - [`PublishError::Change`] if the change cannot be made.
    /// - [`PublishError::Data`] if the data has no JSON form, or the result is not valid for the
    ///   Resource.
    /// - [`PublishError::Store`] if the store refuses the result.
    ///
    /// # Examples
    ///
    /// A change to a Resource with no data is refused:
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
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// use tutti_midi_ci_pe::header::PartialUpdate;
    /// use tutti_midi_ci_pe::responder::PublishError;
    ///
    /// let other = inquiry::Target::try_from(Defined::ChannelList).unwrap();
    /// let mut tells = Vec::new();
    /// let refused = synth.partial(&mut store, &other, PartialUpdate::new(), now, &mut tells);
    /// assert!(matches!(refused, Err(PublishError::NoData(_))));
    /// ```
    pub fn partial(
        &mut self,
        store: &mut store::Store,
        target: &crate::inquiry::Target,
        update: PartialUpdate,
        now: Instant,
        out: &mut impl Extend<Action>,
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
        store: &mut store::Store,
        target: &crate::inquiry::Target,
        what: Pending,
        now: Instant,
        out: &mut impl Extend<Action>,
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
        let kept = &mut self.queue[at].pending;
        *kept = match (&*kept, new) {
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
        store: &mut store::Store,
        peer: Muid,
        now: Instant,
        out: &mut impl Extend<Action>,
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
        store: &mut store::Store,
        peer: Muid,
        id: RequestId,
        sub: &SubscribeId,
        pending: Pending,
        now: Instant,
        out: &mut impl Extend<Action>,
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
        let kept = if message.is_none() {
            store.get(&target).cloned()
        } else {
            None
        };
        if let Some(data) = kept {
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
        out: &mut impl Extend<Action>,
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
