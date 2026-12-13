use super::*;

impl ResourceResponder {
    pub(super) fn busy_wait(&self, target: &ResourceTarget) -> Option<TimeoutWait> {
        self.busy.iter().find(|(t, _)| t == target).map(|(_, w)| *w)
    }

    /// The data a target names.
    pub(super) fn data_of(
        &self,
        store: &ResourceStore,
        target: &ResourceTarget,
    ) -> Result<PeData, Refusal> {
        if *target.resource() == StandardResource::ResourceList {
            return Ok(PeData::ResourceList(store.resource_list()));
        }
        store
            .get(target)
            .cloned()
            .ok_or_else(|| refusal(PeStatus::NotFound, "no data for this resId"))
    }

    pub(super) fn get(
        &self,
        store: &ResourceStore,
        request: &PeRequest,
    ) -> Result<Answer, Refusal> {
        let (mut get, entry) = resolve(store, request)?;
        let streamed = request.flow_control == PeFlowControl::On;
        if streamed {
            get = get.flow_controlled();
        }
        get.check_get(&entry).map_err(refused)?;
        let target = get.target().clone();
        let encoding = get.encoding();
        if let Some(wait) = self.busy_wait(&target) {
            return Ok(Answer::Defer(target, wait));
        }
        let data = self.data_of(store, &target)?;
        let mut reply = PeReply::new(PeStatus::Ok);
        let (media_type, mut bytes) = data.to_wire();
        if let Some(page) = request.page {
            let Some(PeJson::Array(mut items)) = data.to_json().ok() else {
                return Err(refusal(PeStatus::BadRequest, "only a list has pages"));
            };
            let total = items.len();
            let from = usize::try_from(page.offset)
                .unwrap_or(usize::MAX)
                .min(total);
            let to = from.saturating_add(page.limit.get() as usize).min(total);
            reply.total_count = u32::try_from(total).ok();
            items = items[from..to].to_vec();
            bytes = PeJson::Array(items).encode();
        }
        reply.media_type = media_type;
        if let PeData::State(state) = &data {
            state.write_header(&mut reply.extra);
        }
        reply.mutual_encoding = (encoding != PeEncoding::Ascii).then_some(encoding);
        let body = encode_body(encoding, &bytes)
            .map_err(|e| refusal(PeStatus::UnsupportedMedia, e.to_string()))?;
        Ok(if streamed {
            Answer::Streamed(reply, body)
        } else {
            Answer::Reply(reply, body)
        })
    }

    pub(super) fn set(
        &mut self,
        store: &mut ResourceStore,
        peer: Muid,
        request: &PeRequest,
        wire: &[u8],
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) -> Result<Answer, Refusal> {
        let (target, entry) = judged(store, request)?;
        if request.page.is_some() {
            return Err(refusal(PeStatus::BadRequest, "a Set takes no page"));
        }
        let encoding = request.mutual_encoding.unwrap_or(PeEncoding::Ascii);
        SetHeader {
            target: &target,
            scope: request.set_scope,
            encoding,
            media_type: request.media_type.as_ref(),
        }
        .check(&entry)
        .map_err(refused)?;
        // Only a Responder can break the entry's `fcOnSet`: an Initiator takes its
        // Flow Control for a Set from the entry.
        let flow = request.flow_control == PeFlowControl::On;
        if flow && !entry.fc_on_set() {
            return Err(refusal(
                PeStatus::FlowControlUnsupported,
                "the Resource has no Flow Control on Set",
            ));
        }
        if !flow && entry.fc_on_set() {
            return Err(refusal(
                PeStatus::FlowControlRequired,
                "the Resource needs Flow Control on Set",
            ));
        }
        if let Some(wait) = self.busy_wait(&target) {
            return Ok(Answer::Defer(target, wait));
        }
        let bytes = decode_body(encoding, wire, self.settings.body_limit)
            .map_err(|e| refusal(PeStatus::BadRequest, e.to_string()))?;
        let (data, announce) = match request.set_scope {
            PeSetScope::Whole => {
                let data =
                    PeData::decode_bytes(target.resource(), request.media_type.as_ref(), &bytes)
                        .map_err(|e| refusal(PeStatus::BadRequest, e.to_string()))?;
                (data, Pending::Resync)
            }
            PeSetScope::Partial => {
                let json = PeJson::try_from(bytes.as_slice())
                    .map_err(|e| refusal(PeStatus::BadRequest, e.to_string()))?;
                let update = PartialUpdate::try_from(&json)
                    .map_err(|e| refusal(PeStatus::BadRequest, e.to_string()))?;
                let data = self.changed(store, &target, &update).map_err(|e| match e {
                    PublishError::NoData(_) => refusal(PeStatus::NotFound, e.to_string()),
                    other => refusal(PeStatus::BadRequest, other.to_string()),
                })?;
                (data, Pending::Partial(update))
            }
        };
        let mut reply = PeReply::new(PeStatus::Ok);
        let data = match data {
            PeData::State(state) => {
                let state = self.accept_state(store, peer, &target, state, out)?;
                state.write_header(&mut reply.extra);
                PeData::State(state)
            }
            other => other,
        };
        store
            .put(target.res_id().cloned(), data)
            .map_err(|e| refusal(PeStatus::InternalError, e.to_string()))?;
        out.extend([ResponderAction::Event(ResponderEvent::Changed {
            peer,
            target: target.clone(),
            how: request.set_scope,
        })]);
        self.announce(store, &target, announce, now, out);
        Ok(Answer::Reply(reply, Vec::new()))
    }

    /// A State set whole: the device judges the body, gives it its stamp, and the
    /// StateList lists it as it is now (M2-111 §3.3).
    pub(super) fn accept_state(
        &mut self,
        store: &mut ResourceStore,
        peer: Muid,
        target: &ResourceTarget,
        state: PeState,
        out: &mut impl Extend<ResponderAction>,
    ) -> Result<PeState, Refusal> {
        let id = target
            .res_id()
            .and_then(|r| StateId::new(r.as_str()))
            .ok_or_else(|| refusal(PeStatus::BadRequest, "State needs a resId"))?;
        let mut state = state;
        if let Some(device) = self.device.as_mut() {
            if device.judge(&id, Arrival::Whole(&state)) == StateVerdict::Refuse {
                out.extend([ResponderAction::Event(ResponderEvent::StateRefused {
                    peer,
                    state_id: id,
                    at: RefusedAt::End,
                })]);
                return Err(refusal(
                    PeStatus::BadRequest,
                    "the device refused the state",
                ));
            }
            let stamp = device.stamp(&id, &state);
            state = state.stamped_with(stamp);
        }
        store
            .note_state(&id, &state)
            .map_err(|e| refusal(PeStatus::InternalError, e.to_string()))?;
        Ok(state)
    }

    /// The data of `target` with `update` made.
    pub(super) fn changed(
        &self,
        store: &ResourceStore,
        target: &ResourceTarget,
        update: &PartialUpdate,
    ) -> Result<PeData, PublishError> {
        let held = store
            .get(target)
            .cloned()
            .ok_or_else(|| PublishError::NoData(target.resource().clone()))?;
        let json = held.to_json().map_err(|_binary| {
            PeDataError::new(
                target.resource().as_str(),
                crate::fields::PeDataValueError::NotValid(
                    crate::fields::InvalidValueError::NoJsonForm,
                ),
            )
        })?;
        let json = update.apply(&json)?;
        Ok(PeData::decode(target.resource(), &json)?)
    }
}
