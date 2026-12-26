use super::*;
use crate::inquiry;
use crate::resource;
use alloc::boxed::Box;
use tutti_midi_ci::Action as CiAction;

impl Initiator {
    /// Maps the actions of the transaction layer, taking what is made of them (a ResourceList
    /// Get) from the same queue.
    pub(super) fn map(
        &mut self,
        actions: &mut VecDeque<CiAction<transaction::Event>>,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        while let Some(action) = actions.pop_front() {
            match action {
                CiAction::Send(message) => out.extend([Action::Send(message)]),
                CiAction::Event(transaction::Event::Capabilities(Ok(capabilities))) => {
                    out.extend([event(Event::Capabilities(capabilities))]);
                    self.fetch_list(now, actions, out);
                }
                CiAction::Event(transaction::Event::Capabilities(Err(failure))) => {
                    out.extend([event(Event::CapabilitiesFailed(failure))]);
                }
                CiAction::Event(transaction::Event::Reply { request_id, result }) => {
                    self.finished(request_id, result, now, out);
                }
                CiAction::Event(transaction::Event::Subscription(subscription)) => {
                    self.subscription(subscription, now, out)
                }
            }
        }
    }

    /// Asks for the ResourceList: its request goes to `actions`, which `map` is taking from.
    pub(super) fn fetch_list(
        &mut self,
        now: Instant,
        actions: &mut VecDeque<CiAction<transaction::Event>>,
        out: &mut impl Extend<Action>,
    ) {
        let get = transaction::Get::new(Defined::ResourceList.into());
        match self
            .transactions
            .send(transaction::Inquiry::Get(get), now, actions)
        {
            Ok(id) => self.operations.push((id, Operation::List)),
            Err(error) => out.extend([event(Event::ResourceListFailed(error.into()))]),
        }
    }

    pub(super) fn finished(
        &mut self,
        id: RequestId,
        result: Result<transaction::Reply, TransactionError>,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let Some(at) = self.operations.iter().position(|(kept, _)| *kept == id) else {
            return;
        };
        let (_, operation) = self.operations.remove(at);
        let reply = result.map_err(|error| Error::Peer(Box::new(error)));
        match operation {
            Operation::List => match reply.and_then(|r| decode(Defined::ResourceList, &r)) {
                Ok(property::Data::ResourceList(list)) => {
                    self.list = Some(list.clone());
                    self.cache.clear();
                    out.extend([event(Event::ResourceList(list))]);
                }
                Ok(_) => {}
                Err(failure) => out.extend([event(Event::ResourceListFailed(failure))]),
            },
            Operation::Get {
                inquiry,
                target,
                page,
                drops,
            } => {
                let cache_time = reply.as_ref().ok().and_then(|r| r.header.cache_time);
                let total_count = reply.as_ref().ok().and_then(|r| r.header.total_count);
                let result = reply.and_then(|r| decode(target.resource(), &r));
                if let (Ok(data), Some(time)) = (&result, cache_time) {
                    let cached = Cached {
                        data: data.clone(),
                        total_count,
                    };
                    self.cache.keep(&target, page, cached, time, drops, now);
                }
                out.extend([event(Event::Get {
                    inquiry,
                    target,
                    result,
                })]);
            }
            Operation::Walk(walk) => self.walked(walk, reply, now, out),
            Operation::Set { inquiry, target } => {
                let resource = target.resource().clone();
                let message = reply
                    .as_ref()
                    .ok()
                    .and_then(|reply| reply.header.user_message());
                let (result, stamp) = match reply {
                    Ok(r) if resource == Defined::State => {
                        match StateStamp::read(&r.header.extra) {
                            Ok(stamp) => (Ok(r.status()), Some(stamp)),
                            Err(error) => (Err(error.into()), None),
                        }
                    }
                    other => (other.map(|r| r.status()), None),
                };
                if result.is_ok() {
                    self.cache.forget(&target);
                }
                out.extend([event(Event::Set {
                    inquiry,
                    resource,
                    result,
                    message,
                    stamp,
                })]);
            }
            Operation::Subscribe { inquiry, target } => match reply {
                // The transaction layer ends a success with no `subscribeId` as
                // unreadable, so a success here has one.
                Ok(transaction::Reply {
                    header:
                        header::Reply {
                            subscribe_id: Some(subscribe_id),
                            ..
                        },
                    ..
                }) => {
                    self.subs.push(Sub {
                        id: subscribe_id.clone(),
                        target: target.clone(),
                        data: None,
                    });
                    out.extend([event(Event::Subscribed {
                        inquiry,
                        subscribe_id: subscribe_id.clone(),
                        target,
                    })]);
                    self.sync(&subscribe_id, UpdateKind::Initial, now, out);
                }
                Ok(_) => {}
                Err(failure) => out.extend([event(Event::SubscribeFailed {
                    inquiry,
                    target,
                    failure,
                })]),
            },
            Operation::Unsubscribe {
                inquiry,
                subscribe_id,
            } => {
                out.extend([event(Event::Unsubscribed {
                    inquiry,
                    subscribe_id,
                    result: reply.map(|r| r.status()),
                })]);
            }
            Operation::Sync { subscribe_id, how } => {
                let Some(sub) = self.subs.iter_mut().find(|s| s.id == subscribe_id) else {
                    return;
                };
                match reply.and_then(|r| decode(sub.target.resource(), &r)) {
                    Ok(data) => {
                        sub.data = Some(data.clone());
                        out.extend([event(Event::Updated {
                            subscribe_id,
                            target: sub.target.clone(),
                            data,
                            how,
                        })]);
                    }
                    Err(failure) => {
                        sub.data = None;
                        out.extend([event(Event::SyncFailed {
                            subscribe_id,
                            failure,
                        })]);
                    }
                }
            }
        }
    }

    /// A page of a walk arrived: hold it for its `cacheTime`, then ask for the
    /// next, or end the walk.
    pub(super) fn walked(
        &mut self,
        mut walk: Walk,
        reply: Result<transaction::Reply, Error>,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let cache_time = reply.as_ref().ok().and_then(|r| r.header.cache_time);
        let step = reply.and_then(|response| {
            let page = parse(&response)?;
            let total = response
                .header
                .total_count
                .ok_or(PaginationError::NoTotalCount)?;
            Ok((page, total))
        });
        if let (Ok((page, total)), Some(time)) = (&step, cache_time)
            && let Ok(data) = property::Data::decode(walk.target.resource(), page)
        {
            let cached = Cached {
                data,
                total_count: Some(*total),
            };
            let (target, requested, drops) = (walk.target.clone(), walk.requested, walk.drops);
            self.cache
                .keep(&target, Some(requested), cached, time, drops, now);
        }
        match walk.step(step) {
            Stepped::More => {
                let (inquiry, target) = (walk.inquiry, walk.target.clone());
                if let Err(error) = self.walk_on(walk, now, out) {
                    out.extend([event(Event::Get {
                        inquiry,
                        target,
                        result: Err(error.into()),
                    })]);
                }
            }
            Stepped::Ended(result) => self.walk_ended(&walk, result, out),
        }
    }

    /// Takes the pages of the walk that are kept, and asks the peer for the first
    /// that is not.
    pub(super) fn walk_on(
        &mut self,
        mut walk: Walk,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<(), transaction::Error> {
        loop {
            let page = walk.next_page();
            // The walk rebuilds the page's JSON from its decoded data. That keeps what a
            // fresh walk's decode keeps: `x-` properties, and opaque JSON as sent.
            let kept = self
                .cache
                .fresh(&walk.target, Some(page), now)
                .and_then(|c| Some((c.data.to_json().ok()?, c.total_count?)));
            if let Some(kept) = kept {
                match walk.step(Ok(kept)) {
                    Stepped::More => continue,
                    Stepped::Ended(result) => {
                        self.walk_ended(&walk, result, out);
                        return Ok(());
                    }
                }
            }
            walk.requested = page;
            walk.drops = self.cache.drops();
            let get = inquiry::Get::new(walk.target.clone())
                .with_mutual_encoding(walk.encoding)
                .with_page(page);
            self.start(
                transaction::Inquiry::Get((&get).into()),
                Operation::Walk(walk),
                now,
                out,
            )?;
            return Ok(());
        }
    }

    pub(super) fn walk_ended(
        &mut self,
        walk: &Walk,
        result: Result<property::Data, Error>,
        out: &mut impl Extend<Action>,
    ) {
        out.extend([event(Event::Get {
            inquiry: walk.inquiry,
            target: walk.target.clone(),
            result,
        })]);
    }

    /// Gets the data of a Subscription again.
    pub(super) fn sync(
        &mut self,
        id: &SubscribeId,
        how: UpdateKind,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let Some(sub) = self.subs.iter().find(|s| s.id == *id) else {
            return;
        };
        let encoding = self.preferred_encoding(sub.target.resource());
        let get = inquiry::Get::new(sub.target.clone()).with_mutual_encoding(encoding);
        let operation = Operation::Sync {
            subscribe_id: id.clone(),
            how,
        };
        match self.start(
            transaction::Inquiry::Get((&get).into()),
            operation,
            now,
            out,
        ) {
            Ok(()) => {}
            Err(error) => out.extend([event(Event::SyncFailed {
                subscribe_id: id.clone(),
                failure: error.into(),
            })]),
        }
    }

    /// ASCII where the entry takes it, and the first encoding it lists otherwise.
    pub(crate) fn preferred_encoding<R>(&self, resource: &R) -> Mutual
    where
        resource::Resource: PartialEq<R>,
    {
        let listed = self
            .list
            .as_ref()
            .and_then(|l| l.entry(resource))
            .map(resource_list::Entry::encodings);
        match listed {
            Some(encodings) if !encodings.contains(&Mutual::Ascii) => {
                encodings.first().copied().unwrap_or(Mutual::Ascii)
            }
            _ => Mutual::Ascii,
        }
    }

    pub(super) fn subscription(
        &mut self,
        subscription: transaction::Subscription,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        match subscription {
            transaction::Subscription::End {
                subscribe_id,
                resource: _,
            } => {
                if let Some(at) = self.subs.iter().position(|s| s.id == subscribe_id) {
                    let sub = self.subs.remove(at);
                    out.extend([event(Event::SubscriptionEnded {
                        subscribe_id,
                        target: sub.target,
                    })]);
                }
            }
            transaction::Subscription::Notify {
                subscribe_id,
                resource: _,
            } => {
                let Some(sub) = self.subs.iter().find(|s| s.id == subscribe_id) else {
                    return;
                };
                self.cache.forget(&sub.target);
                self.sync(&subscribe_id, UpdateKind::Refreshed, now, out);
            }
            transaction::Subscription::Partial {
                subscribe_id,
                data,
                resource: _,
                media_type: _,
            } => {
                let Some(sub) = self.subs.iter_mut().find(|s| s.id == subscribe_id) else {
                    return;
                };
                self.cache.forget(&sub.target);
                let applied = data.ok().and_then(|bytes| {
                    sub.data
                        .as_ref()
                        .and_then(|kept| apply_partial(kept, &bytes))
                        .map(|d| (d, UpdateKind::Partial))
                });
                self.updated(subscribe_id, applied, now, out);
            }
            transaction::Subscription::Full {
                subscribe_id,
                data,
                resource: _,
                media_type,
            } => {
                let Some(sub) = self.subs.iter_mut().find(|s| s.id == subscribe_id) else {
                    return;
                };
                self.cache.forget(&sub.target);
                let applied = data.ok().and_then(|bytes| {
                    read_full(sub.target.resource(), media_type.as_ref(), &bytes)
                        .map(|d| (d, UpdateKind::Full))
                });
                self.updated(subscribe_id, applied, now, out);
            }
        }
    }

    fn updated(
        &mut self,
        subscribe_id: SubscribeId,
        applied: Option<(property::Data, UpdateKind)>,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let Some(sub) = self.subs.iter_mut().find(|s| s.id == subscribe_id) else {
            return;
        };
        match applied {
            Some((data, how)) => {
                sub.data = Some(data.clone());
                out.extend([event(Event::Updated {
                    subscribe_id,
                    target: sub.target.clone(),
                    data,
                    how,
                })]);
            }
            None => self.sync(&subscribe_id, UpdateKind::Refreshed, now, out),
        }
    }
}

impl header::Reply {
    /// The text of a reply to a Set: `message` (§7.4), else the `msg` of an action (§13.1.1).
    fn user_message(&self) -> Option<header::Message> {
        self.message.clone().or_else(|| {
            let text = self.extra.get("msg")?.as_str()?;
            header::Message::new(text)
        })
    }
}
