use super::*;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange;

/// An Initiator and a Responder joined by a wire that delivers every message.
pub(crate) struct Link {
    pub(crate) init: ResourceInitiator,
    pub(crate) resp: ResourceResponder,
    /// What the Responder serves, handed to each of its calls.
    pub(crate) store: ResourceStore,
    pub(crate) now: Instant,
    pub(crate) events: Vec<ResourceEvent>,
    pub(crate) served: Vec<ResponderEvent>,
    /// Every message, with `true` when it went to the Responder.
    pub(crate) wire: Vec<(bool, ci_message::Message)>,
}

impl Link {
    pub(crate) fn new(store: ResourceStore, max: u32) -> Self {
        Self::taking(store, max, 4)
    }

    /// A link whose Initiator takes `requests` Subscription messages at once.
    pub(crate) fn taking(store: ResourceStore, max: u32, requests: u8) -> Self {
        Self::assembled(store, max, requests, None)
    }

    /// A link whose Responder has `device` judge each State it is set.
    pub(crate) fn judged(
        store: ResourceStore,
        max: u32,
        device: Option<Box<dyn StateDevice>>,
    ) -> Self {
        Self::assembled(store, max, 4, device)
    }

    pub(crate) fn assembled(
        store: ResourceStore,
        max: u32,
        requests: u8,
        device: Option<Box<dyn StateDevice>>,
    ) -> Self {
        let now = Instant::now();
        let mut actions = Vec::new();
        let init = ResourceInitiator::new(
            Muid::new(OURS).unwrap(),
            Muid::new(PEER).unwrap(),
            initiator_settings_taking(max, requests),
            now,
            &mut actions,
        );
        let mut resp = ResourceResponder::new(Muid::new(PEER).unwrap(), responder_settings());
        if let Some(device) = device {
            resp = resp.state_device(device);
        }
        resp.accept(Muid::new(OURS).unwrap(), MaxSysexSize::new(max).unwrap());
        let mut link = Self {
            init,
            resp,
            store,
            now,
            events: Vec::new(),
            served: Vec::new(),
            wire: Vec::new(),
        };
        link.run(actions, Vec::new());
        link
    }

    /// Delivers what each side sent, and what that provoked, until the wire is quiet.
    pub(crate) fn run(&mut self, from_init: Vec<ResourceAction>, from_resp: Vec<ResponderAction>) {
        let mut to_resp: VecDeque<ci_message::Message> = VecDeque::new();
        let mut to_init: VecDeque<ci_message::Message> = VecDeque::new();
        self.absorb_init(from_init, &mut to_resp);
        self.absorb_resp(from_resp, &mut to_init);
        loop {
            if let Some(message) = to_resp.pop_front() {
                self.wire.push((true, message.clone()));
                let actions = collected(|out| {
                    self.resp
                        .on_message(&mut self.store, &Decoded::Message(message), self.now, out)
                });
                self.absorb_resp(actions, &mut to_init);
            } else if let Some(message) = to_init.pop_front() {
                self.wire.push((false, message.clone()));
                let actions = collected(|out| {
                    self.init
                        .on_message(&Decoded::Message(message), self.now, out)
                });
                self.absorb_init(actions, &mut to_resp);
            } else {
                break;
            }
        }
    }

    pub(crate) fn absorb_init(
        &mut self,
        actions: Vec<ResourceAction>,
        to_resp: &mut VecDeque<ci_message::Message>,
    ) {
        for action in actions {
            match action {
                ResourceAction::Send(message) => to_resp.push_back(message),
                ResourceAction::Event(event) => self.events.push(*event),
            }
        }
    }

    pub(crate) fn absorb_resp(
        &mut self,
        actions: Vec<ResponderAction>,
        to_init: &mut VecDeque<ci_message::Message>,
    ) {
        for action in actions {
            match action {
                ResponderAction::Send(message) => to_init.push_back(message),
                ResponderAction::Event(event) => self.served.push(event),
            }
        }
    }

    pub(crate) fn call(
        &mut self,
        made: Result<(CallId, Vec<ResourceAction>), CallError>,
    ) -> CallId {
        let (call, actions) = made.unwrap();
        self.run(actions, Vec::new());
        call
    }

    pub(crate) fn publish(&mut self, actions: Vec<ResponderAction>) {
        self.run(Vec::new(), actions);
    }

    /// The result of the Get that call `call` made.
    pub(crate) fn got(&self, call: CallId) -> Result<data::Property, ResourceError> {
        self.events
            .iter()
            .find_map(|e| match e {
                ResourceEvent::Got {
                    call: c, result, ..
                } if *c == call => Some(result.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no Got for {call:?}: {:?}", self.events))
    }

    pub(crate) fn set_result(&self, call: CallId) -> Result<status::Code, ResourceError> {
        self.events
            .iter()
            .find_map(|e| match e {
                ResourceEvent::Set {
                    call: c, result, ..
                } if *c == call => Some(result.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no Set for {call:?}: {:?}", self.events))
    }

    /// The headers of the Get inquiries the Initiator sent, in order.
    pub(crate) fn get_requests(&self) -> Vec<crate::header::Request> {
        self.wire
            .iter()
            .filter_map(|(to_resp, message)| match message {
                ci_message::Message::PropertyExchange(property_exchange::Message {
                    message: PeCiMessage::Chunk { kind, chunk },
                    ..
                }) if *to_resp
                    && *kind == PeMessageKind::GET_INQUIRY
                    && !chunk.header().is_empty() =>
                {
                    match header::Data::try_from(chunk.header()) {
                        Ok(header::Data::Request(request)) => Some(request),
                        _ => None,
                    }
                }
                _ => None,
            })
            .collect()
    }

    pub(crate) fn updates(&self) -> Vec<(SubscribeId, data::Property, UpdateKind)> {
        self.events
            .iter()
            .filter_map(|e| match e {
                ResourceEvent::Updated {
                    subscribe_id,
                    data,
                    how,
                    ..
                } => Some((subscribe_id.clone(), data.clone(), *how)),
                _ => None,
            })
            .collect()
    }
}
