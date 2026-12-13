use super::*;
use tutti_midi_ci::Action;

impl ResourceInitiator {
    /// Maps the actions of the transaction layer, taking what is made of them (a ResourceList
    /// Get) from the same queue.
    pub(super) fn map(
        &mut self,
        actions: &mut VecDeque<Action<PeEvent>>,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) {
        while let Some(action) = actions.pop_front() {
            match action {
                Action::Send(message) => out.extend([ResourceAction::Send(message)]),
                Action::Event(PeEvent::Capabilities(capabilities)) => {
                    out.extend([event(ResourceEvent::Ready(capabilities))]);
                    self.fetch_list(now, actions, out);
                }
                Action::Event(PeEvent::CapabilitiesFailed(failure)) => {
                    out.extend([event(ResourceEvent::CapabilitiesFailed(failure))]);
                }
                Action::Event(PeEvent::Finished {
                    request_id,
                    outcome,
                }) => self.finished(request_id, outcome, now, out),
                Action::Event(PeEvent::Notification(notification)) => {
                    self.notified(notification, now, out)
                }
            }
        }
    }

    /// Asks for the ResourceList: its request goes to `actions`, which `map` is taking from.
    pub(super) fn fetch_list(
        &mut self,
        now: Instant,
        actions: &mut VecDeque<Action<PeEvent>>,
        out: &mut impl Extend<ResourceAction>,
    ) {
        let get = PeGet::new(StandardResource::ResourceList.name());
        match self.pe.start(PeCall::Get(get), now, actions) {
            Ok(id) => self.ops.push((id, Op::List)),
            Err(error) => out.extend([event(ResourceEvent::ResourceListFailed(error.into()))]),
        }
    }

    pub(super) fn finished(
        &mut self,
        id: PeRequestId,
        outcome: PeOutcome,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) {
        let Some(at) = self.ops.iter().position(|(held, _)| *held == id) else {
            return;
        };
        let (_, op) = self.ops.remove(at);
        let reply = match outcome {
            PeOutcome::Success(response) => Ok(response),
            other => Err(ResourceError::Peer(Box::new(other))),
        };
        match op {
            Op::List => match reply.and_then(|r| decode(StandardResource::ResourceList, &r)) {
                Ok(PeData::ResourceList(list)) => {
                    self.list = Some(list.clone());
                    self.cache.clear();
                    out.extend([event(ResourceEvent::ResourceList(list))]);
                }
                Ok(_) => {}
                Err(failure) => out.extend([event(ResourceEvent::ResourceListFailed(failure))]),
            },
            Op::Get {
                call,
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
                out.extend([event(ResourceEvent::Got {
                    call,
                    target,
                    result,
                })]);
            }
            Op::Walk(walk) => self.walked(walk, reply, now, out),
            Op::Set { call, target } => {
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
                    call,
                    resource,
                    result,
                    stamp,
                })]);
            }
            Op::Subscribe { call, target } => match reply {
                // The transaction layer ends a success with no `subscribeId` as
                // unreadable, so a success here has one.
                Ok(PeResponse {
                    header:
                        PeReply {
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
                        call,
                        subscribe_id: subscribe_id.clone(),
                        target,
                    })]);
                    self.sync(&subscribe_id, UpdateKind::Seeded, now, out);
                }
                Ok(_) => {}
                Err(failure) => out.extend([event(ResourceEvent::SubscribeFailed {
                    call,
                    target,
                    failure,
                })]),
            },
            Op::Unsubscribe { call, subscribe_id } => {
                out.extend([event(ResourceEvent::Unsubscribed {
                    call,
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
        reply: Result<PeResponse, ResourceError>,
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
            && let Ok(data) = PeData::decode(walk.target.resource(), page)
        {
            let cached = Cached {
                data,
                total_count: Some(*total),
            };
            let (target, asked, drops) = (walk.target.clone(), walk.asked, walk.drops);
            self.cache
                .keep(&target, Some(asked), cached, time, drops, now);
        }
        match walk.step(step) {
            Stepped::More => {
                let (call, target) = (walk.call, walk.target.clone());
                if let Err(error) = self.walk_on(walk, now, out) {
                    out.extend([event(ResourceEvent::Got {
                        call,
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
    ) -> Result<(), PeError> {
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
            walk.asked = page;
            walk.drops = self.cache.drops();
            let get = ResourceGet::new(walk.target.clone())
                .encoded(walk.encoding)
                .paged(page);
            self.start(PeCall::Get(pe_get(&get)), Op::Walk(walk), now, out)?;
            return Ok(());
        }
    }

    pub(super) fn walk_ended(
        &mut self,
        walk: &Walk,
        result: Result<PeData, ResourceError>,
        out: &mut impl Extend<ResourceAction>,
    ) {
        out.extend([event(ResourceEvent::Got {
            call: walk.call,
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
        let get = ResourceGet::new(sub.target.clone()).encoded(encoding);
        let op = Op::Sync {
            subscribe_id: id.clone(),
            how,
        };
        match self.start(PeCall::Get(pe_get(&get)), op, now, out) {
            Ok(()) => {}
            Err(error) => out.extend([event(ResourceEvent::SyncFailed {
                subscribe_id: id.clone(),
                failure: error.into(),
            })]),
        }
    }

    /// ASCII where the entry takes it, and the first encoding it lists otherwise.
    pub(super) fn preferred_encoding(&self, resource: &PeResource) -> PeEncoding {
        let listed = self
            .list
            .as_ref()
            .and_then(|l| l.entry(resource))
            .map(ResourceEntry::encodings);
        match listed {
            Some(encodings) if !encodings.contains(&PeEncoding::Ascii) => {
                encodings.first().copied().unwrap_or(PeEncoding::Ascii)
            }
            _ => PeEncoding::Ascii,
        }
    }

    pub(super) fn notified(
        &mut self,
        notification: PeNotification,
        now: Instant,
        out: &mut impl Extend<ResourceAction>,
    ) {
        match notification {
            PeNotification::Ended {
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
            PeNotification::Changed {
                subscribe_id,
                change,
                resource: _,
                media_type,
            } => {
                let Some(sub) = self.subs.iter_mut().find(|s| s.id == subscribe_id) else {
                    return;
                };
                self.cache.forget(&sub.target);
                let applied = match &change {
                    PeChange::Full(bytes) => {
                        read_full(sub.target.resource(), media_type.as_ref(), bytes)
                            .map(|d| (d, UpdateKind::Full))
                    }
                    PeChange::Partial(bytes) => sub
                        .data
                        .as_ref()
                        .and_then(|held| apply_partial(held, bytes))
                        .map(|d| (d, UpdateKind::Partial)),
                    PeChange::Notify | PeChange::Unreadable(_) => None,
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
    }
}
