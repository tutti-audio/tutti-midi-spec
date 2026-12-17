use super::*;
use crate::initiator::InquiryError;
use crate::initiator::InquiryId;
use crate::initiator::UpdateKind;
use tutti_midi_ci::message as ci_message;

/// An Initiator and a Responder joined by a wire that delivers every message.
pub(crate) struct Link {
    pub(crate) init: initiator::Initiator,
    pub(crate) resp: responder::Responder,
    /// What the Responder serves, handed to each of its calls.
    pub(crate) store: store::Store,
    pub(crate) now: Instant,
    pub(crate) events: Vec<initiator::Event>,
    pub(crate) answered: Vec<responder::Event>,
    /// Every message, with `true` when it went to the Responder.
    pub(crate) wire: Vec<(bool, ci_message::Message)>,
}

impl Link {
    pub(crate) fn new(store: store::Store, max: u32) -> Self {
        Self::taking(store, max, 4)
    }

    /// A link whose Initiator takes `requests` Subscription messages at once.
    pub(crate) fn taking(store: store::Store, max: u32, requests: u8) -> Self {
        Self::assembled(store, max, requests, None)
    }

    /// A link whose Responder has `device` judge each State it is set.
    pub(crate) fn with_state_device(
        store: store::Store,
        max: u32,
        device: Option<Box<dyn StateDevice>>,
    ) -> Self {
        Self::assembled(store, max, 4, device)
    }

    pub(crate) fn assembled(
        store: store::Store,
        max: u32,
        requests: u8,
        device: Option<Box<dyn StateDevice>>,
    ) -> Self {
        let now = Instant::from_micros(0);
        let mut actions = Vec::new();
        let init = initiator::Initiator::new(
            Muid::new(OURS).unwrap(),
            Muid::new(PEER).unwrap(),
            initiator_settings_taking(max, requests),
            now,
            &mut actions,
        );
        let mut resp = responder::Responder::new(Muid::new(PEER).unwrap(), responder_settings());
        if let Some(device) = device {
            resp = resp.state_device(device);
        }
        resp.discovered(
            Muid::new(OURS).unwrap(),
            ReceivableMaximumSysExMessageSize::new(max).unwrap(),
        );
        let mut link = Self {
            init,
            resp,
            store,
            now,
            events: Vec::new(),
            answered: Vec::new(),
            wire: Vec::new(),
        };
        link.run(actions, Vec::new());
        link
    }

    /// Delivers what each side sent, and what that provoked, until the wire is quiet.
    pub(crate) fn run(
        &mut self,
        from_init: Vec<initiator::Action>,
        from_resp: Vec<responder::Action>,
    ) {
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
        actions: Vec<initiator::Action>,
        to_resp: &mut VecDeque<ci_message::Message>,
    ) {
        for action in actions {
            match action {
                initiator::Action::Send(message) => to_resp.push_back(message),
                initiator::Action::Event(event) => self.events.push(*event),
            }
        }
    }

    pub(crate) fn absorb_resp(
        &mut self,
        actions: Vec<responder::Action>,
        to_init: &mut VecDeque<ci_message::Message>,
    ) {
        for action in actions {
            match action {
                responder::Action::Send(message) => to_init.push_back(message),
                responder::Action::Event(event) => self.answered.push(event),
            }
        }
    }

    pub(crate) fn inquiry(
        &mut self,
        made: Result<(InquiryId, Vec<initiator::Action>), InquiryError>,
    ) -> InquiryId {
        let (inquiry, actions) = made.unwrap();
        self.run(actions, Vec::new());
        inquiry
    }

    pub(crate) fn publish(&mut self, actions: Vec<responder::Action>) {
        self.run(Vec::new(), actions);
    }

    /// The result of the Get that inquiry `inquiry` made.
    pub(crate) fn got(&self, inquiry: InquiryId) -> Result<property::Data, initiator::Error> {
        self.events
            .iter()
            .find_map(|e| match e {
                initiator::Event::Get {
                    inquiry: c, result, ..
                } if *c == inquiry => Some(result.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no Get for {inquiry:?}: {:?}", self.events))
    }

    pub(crate) fn set_result(&self, inquiry: InquiryId) -> Result<status::Code, initiator::Error> {
        self.events
            .iter()
            .find_map(|e| match e {
                initiator::Event::Set {
                    inquiry: c, result, ..
                } if *c == inquiry => Some(result.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no Set for {inquiry:?}: {:?}", self.events))
    }

    /// The headers of the Get inquiries the Initiator sent, in order.
    pub(crate) fn get_requests(&self) -> Vec<crate::header::Request> {
        self.wire
            .iter()
            .filter_map(|(to_resp, message)| match chunk_of(message) {
                Some((kind, chunk))
                    if *to_resp
                        && kind == MessageKind::GET_INQUIRY
                        && !chunk.header_data().is_empty() =>
                {
                    match header::Data::try_from(chunk.header_data()) {
                        Ok(header::Data::Request(request)) => Some(request),
                        _ => None,
                    }
                }
                _ => None,
            })
            .collect()
    }

    pub(crate) fn updates(&self) -> Vec<(SubscribeId, property::Data, UpdateKind)> {
        self.events
            .iter()
            .filter_map(|e| match e {
                initiator::Event::Updated {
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
