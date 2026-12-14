use super::*;
use crate::resource::resource_list;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange;

/// An Initiator whose peer is the test: it answers what the test says.
pub(crate) struct Script {
    pub(crate) init: initiator::Initiator,
    start: Instant,
    pub(crate) now: Instant,
    pub(crate) events: Vec<initiator::Event>,
    pub(crate) sent: Vec<ci_message::Message>,
}

impl Script {
    /// An Initiator that has the peer's capabilities and a ResourceList of `list`.
    pub(crate) fn new(list: &resource_list::List) -> Self {
        let now = Instant::from_micros(0);
        let mut actions = Vec::new();
        let init = initiator::Initiator::new(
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
        script.peer_sends(|header, destination| {
            property_exchange::Message::CapabilitiesReply(property_exchange::CapabilitiesReply {
                header,
                destination,
                capabilities: Capabilities::new(SimultaneousRequests::new(4).unwrap()),
            })
        });
        let request = script.last_request_id();
        script.reply(
            request,
            status::Code::Ok,
            None,
            &property::Data::ResourceList(list.clone())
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

    pub(crate) fn take(&mut self, actions: Vec<initiator::Action>) {
        for action in actions {
            match action {
                initiator::Action::Send(m) => self.sent.push(m),
                initiator::Action::Event(e) => self.events.push(*e),
            }
        }
    }

    pub(crate) fn peer_sends(
        &mut self,
        message: impl FnOnce(Header, Muid) -> property_exchange::Message,
    ) {
        let decoded = Decoded::Message(ci_message::Message::PropertyExchange(message(
            Header::new(Muid::new(PEER).unwrap()),
            Muid::new(OURS).unwrap(),
        )));
        let actions = collected(|out| self.init.on_message(&decoded, self.now, out));
        self.take(actions);
    }

    pub(crate) fn last_request_id(&self) -> RequestId {
        self.sent
            .iter()
            .rev()
            .find_map(|m| match chunk_of(m) {
                Some((_, chunk)) => Some(chunk.request_id()),
                _ => None,
            })
            .unwrap()
    }

    /// The Request ID of the Get inquiry sent last.
    pub(crate) fn last_get_id(&self) -> RequestId {
        self.sent
            .iter()
            .rev()
            .find_map(|m| match chunk_of(m) {
                Some((kind, chunk)) if kind == MessageKind::GET_INQUIRY => Some(chunk.request_id()),
                _ => None,
            })
            .unwrap()
    }

    /// The Reply to Get of `status`, and `body`, to request `id`.
    pub(crate) fn reply(
        &mut self,
        id: RequestId,
        status: status::Code,
        total: Option<u32>,
        body: &header::Json,
    ) {
        let mut header = header::Reply::new(status);
        header.total_count = total;
        self.reply_with(id, MessageKind::GET_REPLY, header, body.encode());
    }

    pub(crate) fn reply_with(
        &mut self,
        id: RequestId,
        kind: MessageKind,
        header: header::Reply,
        body: Vec<u8>,
    ) {
        let chunks = split_message(
            id,
            &header::Data::Reply(header),
            &body,
            ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        )
        .unwrap();
        for chunk in chunks {
            self.peer_sends(|header, destination| {
                property_exchange::Message::from_kind(kind, header, destination, chunk)
            });
        }
    }

    /// A Subscription message of the peer, with `body`.
    pub(crate) fn subscription(&mut self, id: u8, header: header::Subscription, body: &[u8]) {
        let chunks = split_message(
            RequestId::new(id).unwrap(),
            &header::Data::Subscription(header),
            body,
            ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        )
        .unwrap();
        for chunk in chunks {
            self.peer_sends(|header, destination| {
                property_exchange::Message::from_kind(
                    MessageKind::SUBSCRIPTION_INQUIRY,
                    header,
                    destination,
                    chunk,
                )
            });
        }
    }
}
