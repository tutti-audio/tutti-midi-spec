use super::*;
use crate::resource::Defined;
use crate::resource::list::EntryList;
use crate::resource::resource_list;
use crate::transaction::TransactionError;
use tutti_midi_ci::Action;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange as ci_property_exchange;
use tutti_midi_ci::property_exchange;

pub(crate) fn paginating_list() -> resource_list::List {
    resource_list::List::new().with(
        resource_list::Entry::standard(Defined::ProgramList)
            .build()
            .unwrap(),
    )
}

pub(crate) fn program_page(from: u8, destination: u8) -> header::Json {
    property::Data::ProgramList(EntryList::new((from..destination).map(program).collect()))
        .to_json()
        .unwrap()
}

pub(crate) fn subscribed_script() -> (Script, SubscribeId) {
    let list = resource_list::List::new().with(
        resource_list::Entry::standard(Defined::LocalOn)
            .can_subscribe(true)
            .build()
            .unwrap(),
    );
    let mut script = Script::new(&list);
    let (_, actions) = collected(|out| {
        script
            .init
            .subscribe(&get(Defined::LocalOn), script.now, out)
    })
    .unwrap();
    script.take(actions);
    let start = script.last_request_id();
    let mut reply = header::Reply::new(status::Code::Ok);
    let subscribe_id = SubscribeId::new("s1").unwrap();
    reply.subscribe_id = Some(subscribe_id.clone());
    script.reply_with(start, MessageKind::SUBSCRIPTION_REPLY, reply, Vec::new());
    let seed = script.last_request_id();
    script.reply(seed, status::Code::Ok, None, &header::Json::Bool(false));
    (script, subscribe_id)
}

pub(crate) fn update(change: header::Change, id: &SubscribeId) -> header::Subscription {
    let update = header::Update {
        subscribe_id: id.clone(),
        mutual_encoding: None,
        media_type: None,
        extra: Default::default(),
    };
    match change {
        header::Change::Full(()) => header::Subscription::Full(update),
        header::Change::Partial(()) => header::Subscription::Partial(update),
    }
}

pub(crate) fn notify(id: &SubscribeId) -> header::Subscription {
    header::Subscription::Notify {
        subscribe_id: id.clone(),
        extra: Default::default(),
    }
}

pub(crate) fn sent_gets(script: &Script) -> usize {
    script
        .sent
        .iter()
        .filter(|m| {
            matches!(
                chunk_of(m),
                Some((kind, _))if kind == MessageKind::GET_INQUIRY
            )
        })
        .count()
}

pub(crate) fn from_initiator(message: ci_message::Message) -> Decoded {
    Decoded::Message(message)
}

/// A message from the Initiator to the Responder.
pub(crate) fn pe_message(
    message: impl FnOnce(Header, Muid) -> property_exchange::Message,
) -> Decoded {
    from_initiator(ci_message::Message::PropertyExchange(message(
        Header::new(Muid::new(OURS).unwrap()),
        Muid::new(PEER).unwrap(),
    )))
}

/// An inquiry from the Initiator, all its chunks, and what the Responder did.
pub(crate) fn inquire(
    link: &mut Link,
    kind: MessageKind,
    id: u8,
    header: header::Data,
    body: &[u8],
) -> Vec<responder::Action> {
    let chunks = split_message(
        RequestId::new(id).unwrap(),
        &header,
        body,
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
    )
    .unwrap();
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend(collected(|out| {
            link.responder.on_message(
                &mut link.store,
                &pe_message(|header, destination| {
                    property_exchange::Message::from_kind(kind, header, destination, chunk)
                }),
                link.now,
                out,
            )
        }));
    }
    out
}

pub(crate) fn chunks_of(actions: &[responder::Action]) -> Vec<(MessageKind, Chunk)> {
    actions
        .iter()
        .filter_map(|a| match sent_chunk(a) {
            Some((kind, chunk)) => Some((kind, chunk.clone())),
            _ => None,
        })
        .collect()
}

pub(crate) fn header_of(chunk: &Chunk) -> header::Data {
    header::Data::try_from(chunk.header_data()).unwrap()
}

pub(crate) fn channels(n: u16) -> property::Data {
    property::Data::ChannelList(EntryList::new(vec![channel(n, "Changing")]))
}

pub(crate) fn request_id(actions: &[responder::Action]) -> RequestId {
    chunks_of(actions)[0].1.request_id()
}

pub(crate) fn decode(
    resource: impl Into<resource::Resource>,
    text: &str,
) -> Result<property::Data, property::Error> {
    property::Data::decode(resource, &json(text))
}

pub(crate) fn ok(resource: impl Into<resource::Resource>, text: &str) -> property::Data {
    decode(resource, text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

pub(crate) fn fails(resource: impl Into<resource::Resource>, text: &str) -> property::Error {
    match decode(resource, text) {
        Err(error) => error,
        Ok(data) => panic!("{text} was read as {data:?}"),
    }
}

/// The data written and read again is the data, and its JSON is `text`'s.
pub(crate) fn round_trips(resource: impl Into<resource::Resource>, text: &str) -> property::Data {
    let resource = resource.into();
    let data = ok(resource.clone(), text);
    assert_eq!(data.to_json(), Ok(json(text)), "{text}");
    assert_eq!(
        property::Data::decode(resource, &data.to_json().unwrap()),
        Ok(data.clone())
    );
    data
}

pub(crate) fn entry_of(resource: Defined) -> resource_list::Entry {
    resource_list::Entry::standard(resource).build().unwrap()
}

pub(crate) fn programs(n: u8) -> property::Data {
    property::Data::ProgramList(EntryList::new(vec![crate::testing::program(n)]))
}

/// A Responder and a Get-and-Set Initiator of the transaction layer, without the
/// checks of the ResourceList: what the Responder does with a request it should
/// refuse.
pub(crate) struct Raw {
    pub(crate) init: transaction::Initiator,
    pub(crate) responder: responder::Responder,
    pub(crate) store: store::Store,
    pub(crate) now: Instant,
}

impl Raw {
    pub(crate) fn new() -> Self {
        let now = Instant::from_micros(0);
        let mut actions = Vec::new();
        let init = transaction::Initiator::new(
            Muid::new(OURS).unwrap(),
            Muid::new(PEER).unwrap(),
            initiator_settings(256),
            now,
            &mut actions,
        );
        let mut responder =
            responder::Responder::new(Muid::new(PEER).unwrap(), responder_settings());
        responder.discovered(
            Muid::new(OURS).unwrap(),
            ReceivableMaximumSysExMessageSize::new(256).unwrap(),
        );
        let mut raw = Self {
            init,
            responder,
            store: store(),
            now,
        };
        raw.pump(actions);
        raw
    }

    pub(crate) fn pump(
        &mut self,
        actions: Vec<Action<transaction::Event>>,
    ) -> Vec<Action<transaction::Event>> {
        let mut seen = Vec::new();
        let mut queue: VecDeque<Action<transaction::Event>> = actions.into();
        while let Some(action) = queue.pop_front() {
            match action {
                Action::Send(message) => {
                    for reply in collected(|out| {
                        self.responder.on_message(
                            &mut self.store,
                            &Decoded::Message(message),
                            self.now,
                            out,
                        )
                    }) {
                        if let responder::Action::Send(m) = reply {
                            queue.extend(collected(|out| {
                                self.init.on_message(&Decoded::Message(m), self.now, out)
                            }));
                        }
                    }
                }
                other => seen.push(other),
            }
        }
        seen
    }

    pub(crate) fn result(
        &mut self,
        inquiry: transaction::Inquiry,
    ) -> Result<transaction::Reply, TransactionError> {
        let (_, actions) = collected(|out| self.init.send(inquiry, self.now, out)).unwrap();
        let seen = self.pump(actions);
        seen.into_iter()
            .find_map(|a| match a {
                Action::Event(transaction::Event::Reply { result, .. }) => Some(result),
                _ => None,
            })
            .expect("the request ended")
    }

    pub(crate) fn status(&mut self, inquiry: transaction::Inquiry) -> status::Code {
        match self.result(inquiry) {
            Ok(r) => r.status(),
            Err(TransactionError::Retry(r) | TransactionError::Failed(r)) => r.status(),
            other => panic!("{other:?}"),
        }
    }
}

pub(crate) fn pe_get(name: &str) -> transaction::Get {
    transaction::Get::new(ResourceName::new(name).unwrap())
}

/// A Get of `resource` as the Responder's store holds it: in the first encoding its
/// entry lists, with `entry_id` as the `resId`.
pub(crate) fn pe_get_of(entry: &resource_list::Entry, entry_id: Option<&str>) -> transaction::Get {
    let mut get = pe_get(entry.resource().as_str());
    get.res_id = entry_id.and_then(ResourceId::new);
    get.mutual_encoding = entry.encodings()[0];
    get
}

/// The ResourceList a Responder answers a Get of it with, read off the wire.
pub(crate) fn resource_list_on_the_wire(raw: &mut Raw) -> resource_list::List {
    let Ok(response) = raw.result(transaction::Inquiry::Get(pe_get("ResourceList"))) else {
        panic!("ResourceList was not answered");
    };
    let body = header::Json::try_from(response.body.as_slice()).unwrap();
    match property::Data::decode(Defined::ResourceList, &body) {
        Ok(property::Data::ResourceList(list)) => list,
        other => panic!("{other:?}"),
    }
}

/// The `resId` of the one entry the test store holds of each Resource that has them.
pub(crate) fn entry_id_of(resource: &resource::Resource) -> Option<&'static str> {
    match resource.as_str() {
        "ProgramList" => Some("general"),
        "X-ProgramEdit" => Some("abcd"),
        _ => None,
    }
}

/// A signal of the Initiator about a transaction of the Responder's.
pub(crate) fn signal_message(
    transaction: ci_property_exchange::Transaction,
    signal: Signal,
) -> Decoded {
    let header = Header::new(Muid::new(OURS).unwrap());
    let destination = Muid::new(PEER).unwrap();
    from_initiator(signal.message(transaction, header, destination))
}

/// The Subscription messages among the actions: header and Property Data.
pub(crate) fn updates_of(actions: &[responder::Action]) -> Vec<(header::Subscription, Vec<u8>)> {
    chunks_of(actions)
        .into_iter()
        .filter(|(kind, _)| *kind == MessageKind::SUBSCRIPTION_INQUIRY)
        .filter_map(|(_, chunk)| match header_of(&chunk) {
            header::Data::Subscription(s) => Some((s, chunk.property_data().to_vec())),
            _ => None,
        })
        .collect()
}

pub(crate) fn subscribed_link(
    requests: u8,
    resource: impl Into<resource::Resource>,
    res_id: Option<&str>,
) -> (Link, inquiry::Target) {
    let resource = resource.into();
    let mut link = Link::taking(store(), 256, requests);
    let encoding = if resource == custom("X-Blob") {
        Mutual::Mcoded7
    } else {
        Mutual::Ascii
    };
    let target = match res_id {
        Some(i) => entry_target(resource, i),
        None => crate::testing::target(resource),
    };
    let made = collected(|out| {
        link.init.subscribe(
            &inquiry::Get::new(target.clone()).with_mutual_encoding(encoding),
            link.now,
            out,
        )
    });
    link.inquiry(made);
    assert_eq!(link.responder.subscriptions().count(), 1);
    (link, target)
}

pub(crate) fn flow_get(resource: &str) -> header::Data {
    let mut request = crate::header::Request::new(ResourceName::new(resource).unwrap());
    request.flow_control = FlowControl::On;
    header::Data::Request(request)
}

/// The Subscription Ids the transaction layer answers for are the ones the
/// Resource client holds data for, in the same order. Ids only: the Resource of
/// each is the per-table tests'.
pub(crate) fn assert_one_table(link: &Link) {
    let answered: Vec<_> = link
        .init
        .transactions()
        .subscriptions()
        .map(|(i, _)| i)
        .collect();
    let kept: Vec<_> = link.init.subscriptions().map(|(i, ..)| i).collect();
    assert_eq!(answered, kept);
}

/// A reply of the Initiator to a Subscription message of the Responder's.
pub(crate) fn reply_to_update(
    link: &mut Link,
    id: RequestId,
    status: status::Code,
) -> Vec<responder::Action> {
    let chunks = split_message(
        id,
        &header::Data::Reply(header::Reply::new(status)),
        &[],
        ReceivableMaximumSysExMessageSize::new(256).unwrap(),
    )
    .unwrap();
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend(collected(|out| {
            link.responder.on_message(
                &mut link.store,
                &pe_message(|header, destination| {
                    property_exchange::Message::from_kind(
                        MessageKind::SUBSCRIPTION_REPLY,
                        header,
                        destination,
                        chunk,
                    )
                }),
                link.now,
                out,
            )
        }));
    }
    out
}

pub(crate) fn custom_or_standard(name: &str) -> resource::Resource {
    resource::Resource::from_name(&crate::header::ResourceName::new(name).unwrap())
}

pub(crate) fn selector_channels() -> &'static str {
    r#"[{"channel":1,"bankPC":[0,1,120],"title":"Piano","links":[
        {"resource":"X-AudioOutList","resId":"ch1","role":"selectorAction","title":"Stereo Main",
         "selectedProperty":"output","actionResource":"X-Output","actionResId":"ch1"}]}]"#
}
