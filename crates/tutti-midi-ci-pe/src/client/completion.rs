use super::*;
use tutti_midi_ci::Action;

impl ResourceInitiator {
    /// Maps the actions of the transaction layer, taking what is made of them (a ResourceList
    /// Get) from the same queue.
    pub(super) fn map(
        &mut self,
        actions: &mut VecDeque<Action<exchange::Event>>,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) {
        while let Some(action) = actions.pop_front() {
            match action {
                Action::Send(message) => out.extend([ResourceAction::Send(message)]),
                Action::Event(exchange::Event::Capabilities(Ok(capabilities))) => {
                    out.extend([event(ResourceEvent::Capabilities(capabilities))]);
                    self.fetch_list(now, actions, out);
                }
                Action::Event(exchange::Event::Capabilities(Err(failure))) => {
                    out.extend([event(ResourceEvent::CapabilitiesFailed(failure))]);
                }
                Action::Event(exchange::Event::Reply { request_id, result }) => {
                    self.finished(request_id, result, now, out);
                }
                Action::Event(exchange::Event::Subscription(subscription)) => {
                    self.subscription(subscription, now, out)
                }
            }
        }
    }

    /// Asks for the ResourceList: its request goes to `actions`, which `map` is taking from.
    pub(super) fn fetch_list(
        &mut self,
        now: Instant,
        actions: &mut VecDeque<Action<exchange::Event>>,
        out: &mut impl Extend<ResourceAction>,
    ) {
        let get = exchange::Get::new(StandardResource::ResourceList.to_resource_name());
        match self.pe.send(exchange::Inquiry::Get(get), now, actions) {
            Ok(id) => self.ops.push((id, Op::List)),
            Err(error) => out.extend([event(ResourceEvent::ResourceListFailed(error.into()))]),
        }
    }

    pub(super) fn finished(
        &mut self,
        id: RequestId,
        result: Result<exchange::Reply, TransactionError>,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) {
        let Some(at) = self.ops.iter().position(|(held, _)| *held == id) else {
            return;
        };
        let (_, op) = self.ops.remove(at);
        let reply = result.map_err(|error| ResourceError::Peer(Box::new(error)));
        match op {
            Op::List => match reply.and_then(|r| decode(StandardResource::ResourceList, &r)) {
                Ok(data::Property::ResourceList(list)) => {
                    self.list = Some(list.clone());
                    self.cache.clear();
                    out.extend([event(ResourceEvent::ResourceList(list))]);
                }
                Ok(_) => {}
                Err(failure) => out.extend([event(ResourceEvent::ResourceListFailed(failure))]),
            },
            Op::Get {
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
                out.extend([event(ResourceEvent::Get {
                    inquiry,
                    target,
                    result,
                })]);
            }
            Op::Walk(walk) => self.walked(walk, reply, now, out),
            Op::Set { inquiry, target } => {
                let resource = target.resource().clone();
                let (result, stamp) = match reply {
                    Ok(r) if resource == StandardResource::State => {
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
                out.extend([event(ResourceEvent::Set {
                    inquiry,
                    resource,
                    result,
                    stamp,
                })]);
            }
            Op::Subscribe { inquiry, target } => match reply {
                // The transaction layer ends a success with no `subscribeId` as
                // unreadable, so a success here has one.
                Ok(exchange::Reply {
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
                    out.extend([event(ResourceEvent::Subscribed {
                        inquiry,
                        subscribe_id: subscribe_id.clone(),
                        target,
                    })]);
                    self.sync(&subscribe_id, UpdateKind::Initial, now, out);
                }
                Ok(_) => {}
                Err(failure) => out.extend([event(ResourceEvent::SubscribeFailed {
                    inquiry,
                    target,
                    failure,
                })]),
            },
            Op::Unsubscribe {
                inquiry,
                subscribe_id,
            } => {
                out.extend([event(ResourceEvent::Unsubscribed {
                    inquiry,
                    subscribe_id,
                    result: reply.map(|r| r.status()),
                })]);
            }
            Op::Sync { subscribe_id, how } => {
                let Some(sub) = self.subs.iter_mut().find(|s| s.id == subscribe_id) else {
                    return;
                };
                match reply.and_then(|r| decode(sub.target.resource(), &r)) {
                    Ok(data) => {
                        sub.data = Some(data.clone());
                        out.extend([event(ResourceEvent::Updated {
                            subscribe_id,
                            target: sub.target.clone(),
                            data,
                            how,
                        })]);
                    }
                    Err(failure) => {
                        sub.data = None;
                        out.extend([event(ResourceEvent::SyncFailed {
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
        reply: Result<exchange::Reply, ResourceError>,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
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
            && let Ok(data) = data::Property::decode(walk.target.resource(), page)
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
                    out.extend([event(ResourceEvent::Get {
                        inquiry,
                        target,
                        result: Err(error.into()),
                    })]);
                }
            }
            Stepped::Ended(result) => self.walk_ended(&walk, result, out),
        }
    }

    /// Takes the pages of the walk that are held, and asks the peer for the first
    /// that is not.
    pub(super) fn walk_on(
        &mut self,
        mut walk: Walk,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) -> Result<(), exchange::Error> {
        loop {
            let page = walk.next_page();
            // The walk rebuilds the page's JSON from its decoded data. That keeps what a
            // fresh walk's decode keeps: `x-` properties, and opaque JSON as sent.
            let held = self
                .cache
                .fresh(&walk.target, Some(page), now)
                .and_then(|c| Some((c.data.to_json().ok()?, c.total_count?)));
            if let Some(held) = held {
                match walk.step(Ok(held)) {
                    Stepped::More => continue,
                    Stepped::Ended(result) => {
                        self.walk_ended(&walk, result, out);
                        return Ok(());
                    }
                }
            }
            walk.requested = page;
            walk.drops = self.cache.drops();
            let get = ResourceGet::new(walk.target.clone())
                .with_mutual_encoding(walk.encoding)
                .with_page(page);
            self.start(
                exchange::Inquiry::Get(pe_get(&get)),
                Op::Walk(walk),
                now,
                out,
            )?;
            return Ok(());
        }
    }

    pub(super) fn walk_ended(
        &mut self,
        walk: &Walk,
        result: Result<data::Property, ResourceError>,
        out: &mut impl Extend<ResourceAction>,
    ) {
        out.extend([event(ResourceEvent::Get {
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
        out: &mut impl Extend<ResourceAction>,
    ) {
        let Some(sub) = self.subs.iter().find(|s| s.id == *id) else {
            return;
        };
        let encoding = self.preferred_encoding(sub.target.resource());
        let get = ResourceGet::new(sub.target.clone()).with_mutual_encoding(encoding);
        let op = Op::Sync {
            subscribe_id: id.clone(),
            how,
        };
        match self.start(exchange::Inquiry::Get(pe_get(&get)), op, now, out) {
            Ok(()) => {}
            Err(error) => out.extend([event(ResourceEvent::SyncFailed {
                subscribe_id: id.clone(),
                failure: error.into(),
            })]),
        }
    }

    /// ASCII where the entry takes it, and the first encoding it lists otherwise.
    pub(super) fn preferred_encoding(&self, resource: &kind::Resource) -> Mutual {
        let listed = self
            .list
            .as_ref()
            .and_then(|l| l.entry(resource))
            .map(ResourceEntry::encodings);
        match listed {
            Some(encodings) if !encodings.contains(&Mutual::Ascii) => {
                encodings.first().copied().unwrap_or(Mutual::Ascii)
            }
            _ => Mutual::Ascii,
        }
    }

    pub(super) fn subscription(
        &mut self,
        subscription: exchange::Subscription,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) {
        match subscription {
            exchange::Subscription::End {
                subscribe_id,
                resource: _,
            } => {
                if let Some(at) = self.subs.iter().position(|s| s.id == subscribe_id) {
                    let sub = self.subs.remove(at);
                    out.extend([event(ResourceEvent::SubscriptionEnded {
                        subscribe_id,
                        target: sub.target,
                    })]);
                }
            }
            exchange::Subscription::Notify {
                subscribe_id,
                resource: _,
            } => {
                let Some(sub) = self.subs.iter().find(|s| s.id == subscribe_id) else {
                    return;
                };
                self.cache.forget(&sub.target);
                self.sync(&subscribe_id, UpdateKind::Refreshed, now, out);
            }
            exchange::Subscription::Partial {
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
                        .and_then(|held| apply_partial(held, &bytes))
                        .map(|d| (d, UpdateKind::Partial))
                });
                self.updated(subscribe_id, applied, now, out);
            }
            exchange::Subscription::Full {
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
        applied: Option<(data::Property, UpdateKind)>,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) {
        let Some(sub) = self.subs.iter_mut().find(|s| s.id == subscribe_id) else {
            return;
        };
        match applied {
            Some((data, how)) => {
                sub.data = Some(data.clone());
                out.extend([event(ResourceEvent::Updated {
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
