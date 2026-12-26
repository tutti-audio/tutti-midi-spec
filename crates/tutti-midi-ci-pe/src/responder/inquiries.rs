use super::*;
use crate::store;
use alloc::string::ToString;
use alloc::vec::Vec;

impl Responder {
    pub(super) fn busy_wait(&self, target: &crate::inquiry::Target) -> Option<timeout::Wait> {
        self.busy.iter().find(|(t, _)| t == target).map(|(_, w)| *w)
    }

    /// The data a target names.
    pub(super) fn data_of(
        &self,
        store: &store::Store,
        target: &crate::inquiry::Target,
    ) -> Result<property::Data, Refusal> {
        if *target.resource() == Defined::ResourceList {
            return Ok(property::Data::ResourceList(store.resource_list()));
        }
        store
            .get(target)
            .cloned()
            .ok_or_else(|| refusal(status::Code::ResourceNotFound, "no data for this resId"))
    }

    pub(super) fn get(
        &self,
        store: &store::Store,
        request: &header::Request,
    ) -> Result<Handled, Refusal> {
        let (mut get, entry) = resolve(store, request)?;
        let streamed = request.flow_control == FlowControl::On;
        if streamed {
            get = get.with_flow_control(FlowControl::On);
        }
        get.check_get(&entry).map_err(refused)?;
        let target = get.target().clone();
        let encoding = get.encoding();
        if let Some(wait) = self.busy_wait(&target) {
            return Ok(Handled::Defer(target, wait));
        }
        let data = self.data_of(store, &target)?;
        let mut reply = header::Reply::new(status::Code::Ok);
        let (media_type, mut bytes) = data.to_wire();
        if let Some(page) = request.page {
            let Some(header::Json::Array(mut items)) = data.to_json().ok() else {
                return Err(refusal(status::Code::BadRequest, "only a list has pages"));
            };
            let total = items.len();
            let from = usize::try_from(page.offset)
                .unwrap_or(usize::MAX)
                .min(total);
            let to = from.saturating_add(page.limit.get() as usize).min(total);
            reply.total_count = u32::try_from(total).ok();
            items = items[from..to].to_vec();
            bytes = header::Json::Array(items).encode();
        }
        reply.media_type = media_type;
        if let property::Data::State(state) = &data {
            state.write_header(&mut reply.extra);
        }
        reply.mutual_encoding = (encoding != Mutual::Ascii).then_some(encoding);
        let body = encode_body(encoding, &bytes)
            .map_err(|e| refusal(status::Code::UnsupportedMediaType, e.to_string()))?;
        Ok(if streamed {
            Handled::Streamed(reply, body)
        } else {
            Handled::Reply(reply, body)
        })
    }

    pub(super) fn set(
        &mut self,
        store: &mut store::Store,
        peer: Muid,
        request: &header::Request,
        wire: &[u8],
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<Handled, Refusal> {
        let (target, entry) = target_of(store, request)?;
        if request.page.is_some() {
            return Err(refusal(status::Code::BadRequest, "a Set takes no page"));
        }
        let encoding = request.mutual_encoding.unwrap_or(Mutual::Ascii);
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
        let flow = request.flow_control == FlowControl::On;
        if flow && !entry.fc_on_set() {
            return Err(refusal(
                status::Code::FlowControlNotSupported,
                "the Resource has no Flow Control on Set",
            ));
        }
        if !flow && entry.fc_on_set() {
            return Err(refusal(
                status::Code::FlowControlRequired,
                "the Resource needs Flow Control on Set",
            ));
        }
        if let Some(wait) = self.busy_wait(&target) {
            return Ok(Handled::Defer(target, wait));
        }
        let bytes = decode_body(encoding, wire, self.settings.body_limit)
            .map_err(|e| refusal(status::Code::BadRequest, e.to_string()))?;
        let (data, announce) = match request.set_scope {
            Change::Full(()) => {
                let data = property::Data::decode_bytes(
                    target.resource(),
                    request.media_type.as_ref(),
                    &bytes,
                )
                .map_err(|e| refusal(status::Code::BadRequest, e.to_string()))?;
                (data, Pending::Resync)
            }
            Change::Partial(()) => {
                let json = header::Json::try_from(bytes.as_slice())
                    .map_err(|e| refusal(status::Code::BadRequest, e.to_string()))?;
                let update = PartialUpdate::try_from(&json)
                    .map_err(|e| refusal(status::Code::BadRequest, e.to_string()))?;
                let data = self.changed(store, &target, &update).map_err(|e| match e {
                    PublishError::NoData(_) => {
                        refusal(status::Code::ResourceNotFound, e.to_string())
                    }
                    other => refusal(status::Code::BadRequest, other.to_string()),
                })?;
                (data, Pending::Partial(update))
            }
        };
        let mut reply = header::Reply::new(status::Code::Ok);
        let data = match data {
            property::Data::State(state) => {
                let state = self.accept_state(store, peer, &target, state, out)?;
                state.write_header(&mut reply.extra);
                property::Data::State(state)
            }
            other => other,
        };
        let message = self
            .reply_message
            .as_mut()
            .and_then(|writer| writer.message(&target, &data));
        store.put(target.res_id().cloned(), data).map_err(|error| {
            // A value the Resource cannot take is the sender's; the rest are the app's.
            let status = match error {
                store::Error::UnknownMode(_) | store::Error::TooFewModes => {
                    status::Code::BadRequest
                }
                _ => status::Code::InternalDeviceError,
            };
            refusal(status, error.to_string())
        })?;
        out.extend([Action::Event(Event::Set {
            peer,
            target: target.clone(),
            how: request.set_scope,
        })]);
        self.announce(store, &target, announce, now, out);
        // §13.1.1 and §13.1.2 call the text of an action's reply `msg`.
        if let (Some(message), Some(name)) = (message, header::PropertyName::new("msg")) {
            // `msg` is not a name the header keeps, and a string is a scalar.
            let _ = reply
                .extra
                .insert(name, header::Json::from(message.as_str()));
        }
        Ok(Handled::Reply(reply, Vec::new()))
    }

    /// A State set whole: the device judges the body, gives it its stamp, and the
    /// StateList lists it as it is now (M2-111 §3.3).
    pub(super) fn accept_state(
        &mut self,
        store: &mut store::Store,
        peer: Muid,
        target: &crate::inquiry::Target,
        state: state::Body,
        out: &mut impl Extend<Action>,
    ) -> Result<state::Body, Refusal> {
        let id = target
            .res_id()
            .and_then(|r| StateId::new(r.as_str()))
            .ok_or_else(|| refusal(status::Code::BadRequest, "State needs a resId"))?;
        let mut state = state;
        if let Some(device) = self.device.as_mut() {
            if device.check(&id, Arrival::Whole(&state)) == StateCheck::Invalid {
                out.extend([Action::Event(Event::StateRefused {
                    peer,
                    state_id: id,
                    refused_at: RefusedAt::End,
                })]);
                return Err(refusal(
                    status::Code::BadRequest,
                    "the device refused the state",
                ));
            }
            let stamp = device.stamp(&id, &state);
            state = state.stamped_with(stamp);
        }
        store
            .note_state(&id, &state)
            .map_err(|e| refusal(status::Code::InternalDeviceError, e.to_string()))?;
        Ok(state)
    }

    /// The data of `target` with `update` made.
    pub(super) fn changed(
        &self,
        store: &store::Store,
        target: &crate::inquiry::Target,
        update: &PartialUpdate,
    ) -> Result<property::Data, PublishError> {
        let kept = store
            .get(target)
            .cloned()
            .ok_or_else(|| PublishError::NoData(target.resource().clone()))?;
        let json = kept.to_json().map_err(|_binary| {
            property::Error::new(
                target.resource().as_str(),
                crate::property::ValueError::NotValid(
                    crate::property::InvalidValueError::NoJsonForm,
                ),
            )
        })?;
        let json = update.apply(&json)?;
        Ok(property::Data::decode(target.resource(), &json)?)
    }
}
