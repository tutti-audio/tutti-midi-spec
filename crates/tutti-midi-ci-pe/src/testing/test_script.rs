use super::*;
use crate::resource::resource_list;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange;

/// An Initiator whose peer is the test: it answers what the test says.
pub(crate) struct Script {
    pub(crate) init: ResourceInitiator,
    start: Instant,
    pub(crate) now: Instant,
    pub(crate) events: Vec<ResourceEvent>,
    pub(crate) sent: Vec<ci_message::Message>,
}

impl Script {
    /// An Initiator that has the peer's capabilities and a ResourceList of `list`.
    pub(crate) fn new(list: &resource_list::List) -> Self {
        let now = Instant::now();
        let mut actions = Vec::new();
        let init = ResourceInitiator::new(
            Muid::new(OURS).unwrap(),
            Muid::new(PEER).unwrap(),
            initiator_settings(512),
            now,
            &mut actions,
        );
        let mut script = Self {
            init,
            start: now,
            now,
            events: Vec::new(),
            sent: Vec::new(),
        };
        script.take(actions);
        let caps = PeCiMessage::CapabilitiesReply(PeCapabilities::new(
            SimultaneousRequests::new(4).unwrap(),
        ));
        script.peer_sends(caps);
        let request = script.last_request_id();
        script.reply(
            request,
            status::Code::Ok,
            None,
            &data::Property::ResourceList(list.clone())
                .to_json()
                .unwrap(),
        );
        script.events.clear();
        script.sent.clear();
        script
    }

    /// The script with its Initiator keeping the cache `scope`.
    pub(crate) fn cache_scope(self, scope: cache::Scope) -> Self {
        Self {
            init: self.init.cache_scope(scope),
            ..self
        }
    }

    /// The instant the script began at.
    pub(crate) fn start(&self) -> Instant {
        self.start
    }

    pub(crate) fn take(&mut self, actions: Vec<ResourceAction>) {
        for action in actions {
            match action {
                ResourceAction::Send(m) => self.sent.push(m),
                ResourceAction::Event(e) => self.events.push(*e),
            }
        }
    }

    pub(crate) fn peer_sends(&mut self, message: PeCiMessage) {
        let decoded = Decoded::Message(ci_message::Message::PropertyExchange(
            property_exchange::Message {
                header: Header::new(Muid::new(PEER).unwrap()),
                destination: Muid::new(OURS).unwrap(),
                message,
            },
        ));
        let actions = collected(|out| self.init.on_message(&decoded, self.now, out));
        self.take(actions);
    }

    pub(crate) fn last_request_id(&self) -> PeRequestId {
        self.sent
            .iter()
            .rev()
            .find_map(|m| match m {
                ci_message::Message::PropertyExchange(property_exchange::Message {
                    message: PeCiMessage::Chunk { chunk, .. },
                    ..
                }) => Some(chunk.request_id()),
                _ => None,
            })
            .unwrap()
    }

    /// The Request ID of the Get inquiry sent last.
    pub(crate) fn last_get_id(&self) -> PeRequestId {
        self.sent
            .iter()
            .rev()
            .find_map(|m| match m {
                ci_message::Message::PropertyExchange(property_exchange::Message {
                    message: PeCiMessage::Chunk { kind, chunk },
                    ..
                }) if *kind == PeMessageKind::GET_INQUIRY => Some(chunk.request_id()),
                _ => None,
            })
            .unwrap()
    }

    /// The Reply to Get of `status`, and `body`, to request `id`.
    pub(crate) fn reply(
        &mut self,
        id: PeRequestId,
        status: status::Code,
        total: Option<u32>,
        body: &header::Json,
    ) {
        let mut header = header::Reply::new(status);
        header.total_count = total;
        self.reply_with(id, PeMessageKind::GET_REPLY, header, body.encode());
    }

    pub(crate) fn reply_with(
        &mut self,
        id: PeRequestId,
        kind: PeMessageKind,
        header: header::Reply,
        body: Vec<u8>,
    ) {
        let chunks = split_message(
            id,
            &header::Data::Reply(header),
            &body,
            MaxSysexSize::new(512).unwrap(),
        )
        .unwrap();
        for chunk in chunks {
            self.peer_sends(PeCiMessage::Chunk { kind, chunk });
        }
    }

    /// A Subscription message of the peer, with `body`.
    pub(crate) fn subscription(&mut self, id: u8, header: header::Subscription, body: &[u8]) {
        let chunks = split_message(
            PeRequestId::new(id).unwrap(),
            &header::Data::Subscription(header),
            body,
            MaxSysexSize::new(512).unwrap(),
        )
        .unwrap();
        for chunk in chunks {
            self.peer_sends(PeCiMessage::Chunk {
                kind: PeMessageKind::SUBSCRIPTION_INQUIRY,
                chunk,
            });
        }
    }
}
