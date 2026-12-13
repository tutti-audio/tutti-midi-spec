//! The rigs the unit tests of the crate share: a scripted peer, an Initiator linked to a
//! Responder, and the data they carry.

use crate::cache::PeCacheScope;
use crate::resource::state::StateDevice;
use crate::*;
use std::collections::VecDeque;
use tutti_midi_ci::BodyLimit;
use tutti_midi_ci::BufferLimit;
use tutti_midi_ci::CiHeader;
use tutti_midi_ci::CiMessage;
use tutti_midi_ci::Decoded;
use tutti_midi_ci::Initiator;
use tutti_midi_ci::JsonPointer;
use tutti_midi_ci::MaxSysexSize;
use tutti_midi_ci::MediaType;
use tutti_midi_ci::Muid;
use tutti_midi_ci::PeAction;
use tutti_midi_ci::PeAnswer;
use tutti_midi_ci::PeCall;
use tutti_midi_ci::PeCapabilities;
use tutti_midi_ci::PeChunk;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeEncoding;
use tutti_midi_ci::PeFlowControl;
use tutti_midi_ci::PeGet;
use tutti_midi_ci::PeHeader;
use tutti_midi_ci::PeInitiator;
use tutti_midi_ci::PeJson;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeOutcome;
use tutti_midi_ci::PeReassemblyLimits;
use tutti_midi_ci::PeReply;
use tutti_midi_ci::PeRequestId;
use tutti_midi_ci::PeSettings;
use tutti_midi_ci::PeSignal;
use tutti_midi_ci::PeStatus;
use tutti_midi_ci::PeSubscription;
use tutti_midi_ci::PeTransaction;
use tutti_midi_ci::PeUpdateCommand;
use tutti_midi_ci::ResourceId;
use tutti_midi_ci::ResourceName;
use tutti_midi_ci::SimultaneousRequests;
use tutti_midi_ci::StreamLimit;
use tutti_midi_ci::SubscribeId;
use tutti_midi_ci::split_message;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_test_support::collected;
use tutti_ump::Bank;
use tutti_ump::U7;
use web_time::Instant;

pub(crate) fn json(text: &str) -> PeJson {
    PeJson::try_from(text.as_bytes()).unwrap()
}

pub(crate) fn id(text: &str) -> ResourceId {
    ResourceId::new(text).unwrap()
}

pub(crate) fn text(text: &str) -> PeText {
    PeText::new(text).unwrap()
}

pub(crate) fn custom_name(name: &str) -> CustomResource {
    CustomResource::new(name).unwrap()
}

/// The entry of the manufacturer Resource `name` with the schema `schema`.
pub(crate) fn custom_entry(name: &str, schema: &str) -> ResourceEntryBuilder<UntypedResource> {
    ResourceEntry::custom(custom_name(name), json(schema))
}

pub(crate) fn custom(name: &str) -> PeResource {
    custom_name(name).into()
}

pub(crate) fn target(resource: impl Into<PeResource>) -> ResourceTarget {
    ResourceTarget::try_from(resource.into()).unwrap()
}

pub(crate) fn entry_target(resource: impl Into<PeResource>, res_id: &str) -> ResourceTarget {
    ResourceTarget::entry(resource, id(res_id)).unwrap()
}

pub(crate) fn get(resource: impl Into<PeResource>) -> ResourceGet {
    ResourceGet::new(target(resource))
}

pub(crate) fn pointer(text: &str) -> JsonPointer {
    JsonPointer::new(text).unwrap()
}

pub(crate) fn program(n: u8) -> PeProgramEntry {
    PeProgramEntry::new(
        text(&format!("Program {n}")),
        PeBankProgram {
            bank: Bank {
                msb: U7::new(0).unwrap(),
                lsb: U7::new(0).unwrap(),
            },
            program: U7::new(n).unwrap(),
        },
    )
}

pub(crate) fn channel(n: u16, title: &str) -> PeChannelEntry {
    PeChannelEntry::new(text(title), PeChannel::new(n).unwrap())
}

pub(crate) fn device_info() -> PeDeviceInfo {
    device_info_table_6()
}

/// M2-105 Table 6's data.
pub(crate) fn device_info_table_6() -> PeDeviceInfo {
    let table_6 = json(
        r#"{"version":"1.0","manufacturerId":[125,0,0],"manufacturer":"Educational Use",
        "familyId":[0,0],"family":"Test Range","modelId":[48,0],"model":"MIDI-CI Test Workbench",
        "versionId":[0,0,1,0],"links":[{"resource":"X-SystemSettings"}]}"#,
    );
    match PeData::decode(StandardResource::DeviceInfo, &table_6) {
        Ok(PeData::DeviceInfo(info)) => info,
        other => panic!("{other:?}"),
    }
}

pub(crate) fn program_edit() -> PeData {
    // M2-103 Table 32.
    PeData::decode(
        custom("X-ProgramEdit"),
        &json(
            r#"{"name":"PIANO 4","lfoSpeed":30,"lfoWaveform":"triangle",
            "pitchEnvelope":{"rates":[94,67,95,60],"levels":[50,50,50,50]}}"#,
        ),
    )
    .unwrap()
}

/// A device with the Resources the tests use.
pub(crate) fn store() -> ResourceStore {
    let mut store = ResourceStore::new();
    store.declare(
        ResourceEntry::standard(StandardResource::DeviceInfo)
            .build()
            .unwrap(),
    );
    store.put(None, PeData::DeviceInfo(device_info())).unwrap();
    store.declare(
        ResourceEntry::standard(StandardResource::ChannelList)
            .can_subscribe(true)
            .fc_on_get(true)
            .encodings(vec![
                PeEncoding::Ascii,
                PeEncoding::Mcoded7,
                PeEncoding::ZlibMcoded7,
            ])
            .build()
            .unwrap(),
    );
    store
        .put(
            None,
            PeData::ChannelList(EntryList::new(vec![
                channel(1, "Lead"),
                channel(10, "Drums"),
            ])),
        )
        .unwrap();
    store.declare(
        ResourceEntry::standard(StandardResource::ProgramList)
            .build()
            .unwrap(),
    );
    store
        .put(
            Some(id("general")),
            PeData::ProgramList(EntryList::new((0..7).map(program).collect())),
        )
        .unwrap();
    store.declare(
        ResourceEntry::standard(StandardResource::LocalOn)
            .build()
            .unwrap(),
    );
    store.put(None, PeData::LocalOn(false)).unwrap();
    store.declare(
        ResourceEntry::standard(StandardResource::ChannelMode)
            .build()
            .unwrap(),
    );
    store
        .put(None, PeData::ChannelMode(PeMidiMode::OmniOffPoly))
        .unwrap();
    store.declare(
        custom_entry(
            "X-ProgramEdit",
            r#"{"title":"Program Edit","type":"object"}"#,
        )
        .can_set(CanSet::Partial)
        .require_res_id(true)
        .can_subscribe(true)
        .build()
        .unwrap(),
    );
    store.put(Some(id("abcd")), program_edit()).unwrap();
    for (name, flow) in [("X-Blob", false), ("X-BigBlob", true)] {
        let blob = custom_entry(name, r#"{"title":"Blob"}"#)
            .can_set(CanSet::Full)
            .fc_on_set(flow)
            .can_subscribe(true)
            .media_types(vec![octets()])
            .encodings(vec![PeEncoding::Mcoded7])
            .build()
            .unwrap();
        store.declare(blob);
        store.put(None, blob_data(name, &blob_bytes(300))).unwrap();
    }
    store
}

pub(crate) fn octets() -> MediaType {
    MediaType::new("application/octet-stream").unwrap()
}

/// `len` bytes, the top bit of some set, which only an encoding carries.
pub(crate) fn blob_bytes(len: usize) -> Vec<u8> {
    (0..len).map(|n| (n * 7 % 256) as u8).collect()
}

pub(crate) fn blob_data(name: &str, bytes: &[u8]) -> PeData {
    PeData::Opaque(PeOpaque::binary(
        custom_name(name),
        PeBinary::new(octets(), bytes.to_vec()).unwrap(),
    ))
}

pub(crate) fn initiator_settings(max: u32) -> PeSettings {
    initiator_settings_taking(max, 4)
}

/// Settings of an Initiator that takes `requests` Subscription messages at once.
pub(crate) fn initiator_settings_taking(max: u32, requests: u8) -> PeSettings {
    PeSettings {
        capabilities: PeCapabilities::new(SimultaneousRequests::new(requests).unwrap()),
        peer_max_sysex: MaxSysexSize::new(max).unwrap(),
        reassembly: PeReassemblyLimits {
            streams: StreamLimit::new(8).unwrap(),
            bytes: BufferLimit::new(1 << 20).unwrap(),
        },
        body_limit: BodyLimit::new(1 << 16).unwrap(),
    }
}

pub(crate) fn responder_settings() -> ResponderSettings {
    ResponderSettings {
        capabilities: PeCapabilities::new(SimultaneousRequests::new(4).unwrap()),
        reassembly: PeReassemblyLimits {
            streams: StreamLimit::new(8).unwrap(),
            bytes: BufferLimit::new(1 << 20).unwrap(),
        },
        body_limit: BodyLimit::new(1 << 16).unwrap(),
    }
}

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
    pub(crate) wire: Vec<(bool, CiMessage)>,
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
        let mut to_resp: VecDeque<CiMessage> = VecDeque::new();
        let mut to_init: VecDeque<CiMessage> = VecDeque::new();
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
        to_resp: &mut VecDeque<CiMessage>,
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
        to_init: &mut VecDeque<CiMessage>,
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
    pub(crate) fn got(&self, call: CallId) -> Result<PeData, ResourceError> {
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

    pub(crate) fn set_result(&self, call: CallId) -> Result<PeStatus, ResourceError> {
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
    pub(crate) fn get_requests(&self) -> Vec<tutti_midi_ci::PeRequest> {
        self.wire
            .iter()
            .filter_map(|(to_resp, message)| match message {
                CiMessage::PropertyExchange {
                    message: PeCiMessage::Chunk { kind, chunk },
                    ..
                } if *to_resp
                    && *kind == PeMessageKind::GET_INQUIRY
                    && !chunk.header().is_empty() =>
                {
                    match PeHeader::try_from(chunk.header()) {
                        Ok(PeHeader::Request(request)) => Some(request),
                        _ => None,
                    }
                }
                _ => None,
            })
            .collect()
    }

    pub(crate) fn updates(&self) -> Vec<(SubscribeId, PeData, UpdateKind)> {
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

/// An Initiator whose peer is the test: it answers what the test says.
pub(crate) struct Script {
    pub(crate) init: ResourceInitiator,
    start: Instant,
    pub(crate) now: Instant,
    pub(crate) events: Vec<ResourceEvent>,
    pub(crate) sent: Vec<CiMessage>,
}

impl Script {
    /// An Initiator that has the peer's capabilities and a ResourceList of `list`.
    pub(crate) fn new(list: &PeResourceList) -> Self {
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
            PeStatus::Ok,
            None,
            &PeData::ResourceList(list.clone()).to_json().unwrap(),
        );
        script.events.clear();
        script.sent.clear();
        script
    }

    /// The script with its Initiator keeping the cache `scope`.
    pub(crate) fn cache_scope(self, scope: PeCacheScope) -> Self {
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
        let decoded = Decoded::Message(CiMessage::PropertyExchange {
            header: CiHeader::new(Muid::new(PEER).unwrap()),
            destination: Muid::new(OURS).unwrap(),
            message,
        });
        let actions = collected(|out| self.init.on_message(&decoded, self.now, out));
        self.take(actions);
    }

    pub(crate) fn last_request_id(&self) -> PeRequestId {
        self.sent
            .iter()
            .rev()
            .find_map(|m| match m {
                CiMessage::PropertyExchange {
                    message: PeCiMessage::Chunk { chunk, .. },
                    ..
                } => Some(chunk.request_id()),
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
                CiMessage::PropertyExchange {
                    message: PeCiMessage::Chunk { kind, chunk },
                    ..
                } if *kind == PeMessageKind::GET_INQUIRY => Some(chunk.request_id()),
                _ => None,
            })
            .unwrap()
    }

    /// The Reply to Get of `status`, and `body`, to request `id`.
    pub(crate) fn reply(
        &mut self,
        id: PeRequestId,
        status: PeStatus,
        total: Option<u32>,
        body: &PeJson,
    ) {
        let mut header = PeReply::new(status);
        header.total_count = total;
        self.reply_with(id, PeMessageKind::GET_REPLY, header, body.encode());
    }

    pub(crate) fn reply_with(
        &mut self,
        id: PeRequestId,
        kind: PeMessageKind,
        header: PeReply,
        body: Vec<u8>,
    ) {
        let chunks = split_message(
            id,
            &PeHeader::Reply(header),
            &body,
            MaxSysexSize::new(512).unwrap(),
        )
        .unwrap();
        for chunk in chunks {
            self.peer_sends(PeCiMessage::Chunk { kind, chunk });
        }
    }

    /// A Subscription message of the peer, with `body`.
    pub(crate) fn subscription(&mut self, id: u8, header: PeSubscription, body: &[u8]) {
        let chunks = split_message(
            PeRequestId::new(id).unwrap(),
            &PeHeader::Subscription(header),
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

pub(crate) fn paginating_list() -> PeResourceList {
    PeResourceList::new().with(
        ResourceEntry::standard(StandardResource::ProgramList)
            .build()
            .unwrap(),
    )
}

pub(crate) fn program_page(from: u8, destination: u8) -> PeJson {
    PeData::ProgramList(EntryList::new((from..destination).map(program).collect()))
        .to_json()
        .unwrap()
}

pub(crate) fn subscribed_script() -> (Script, SubscribeId) {
    let list = PeResourceList::new().with(
        ResourceEntry::standard(StandardResource::LocalOn)
            .can_subscribe(true)
            .build()
            .unwrap(),
    );
    let mut script = Script::new(&list);
    let (_, actions) = collected(|out| {
        script
            .init
            .subscribe(&get(StandardResource::LocalOn), script.now, out)
    })
    .unwrap();
    script.take(actions);
    let start = script.last_request_id();
    let mut reply = PeReply::new(PeStatus::Ok);
    let subscribe_id = SubscribeId::new("s1").unwrap();
    reply.subscribe_id = Some(subscribe_id.clone());
    script.reply_with(start, PeMessageKind::SUBSCRIPTION_REPLY, reply, Vec::new());
    let seed = script.last_request_id();
    script.reply(seed, PeStatus::Ok, None, &PeJson::Bool(false));
    (script, subscribe_id)
}

pub(crate) fn update(command: PeUpdateCommand, id: &SubscribeId) -> PeSubscription {
    PeSubscription::Update {
        command,
        subscribe_id: id.clone(),
        mutual_encoding: None,
        media_type: None,
        extra: Default::default(),
    }
}

pub(crate) fn sent_gets(script: &Script) -> usize {
    script
        .sent
        .iter()
        .filter(|m| {
            matches!(
                m,
                CiMessage::PropertyExchange {
                    message: PeCiMessage::Chunk { kind, .. },
                    ..
                } if *kind == PeMessageKind::GET_INQUIRY
            )
        })
        .count()
}

pub(crate) fn from_initiator(message: CiMessage) -> Decoded {
    Decoded::Message(message)
}

/// A message from the Initiator to the Responder.
pub(crate) fn pe_message(message: PeCiMessage) -> Decoded {
    from_initiator(CiMessage::PropertyExchange {
        header: CiHeader::new(Muid::new(OURS).unwrap()),
        destination: Muid::new(PEER).unwrap(),
        message,
    })
}

/// An inquiry from the Initiator, all its chunks, and what the Responder did.
pub(crate) fn inquire(
    link: &mut Link,
    kind: PeMessageKind,
    id: u8,
    header: PeHeader,
    body: &[u8],
) -> Vec<ResponderAction> {
    let chunks = split_message(
        PeRequestId::new(id).unwrap(),
        &header,
        body,
        MaxSysexSize::new(512).unwrap(),
    )
    .unwrap();
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend(collected(|out| {
            link.resp.on_message(
                &mut link.store,
                &pe_message(PeCiMessage::Chunk { kind, chunk }),
                link.now,
                out,
            )
        }));
    }
    out
}

pub(crate) fn chunks_of(actions: &[ResponderAction]) -> Vec<(PeMessageKind, PeChunk)> {
    actions
        .iter()
        .filter_map(|a| match a {
            ResponderAction::Send(CiMessage::PropertyExchange {
                message: PeCiMessage::Chunk { kind, chunk },
                ..
            }) => Some((*kind, chunk.clone())),
            _ => None,
        })
        .collect()
}

pub(crate) fn header_of(chunk: &PeChunk) -> PeHeader {
    PeHeader::try_from(chunk.header()).unwrap()
}

pub(crate) fn channels(n: u16) -> PeData {
    PeData::ChannelList(EntryList::new(vec![channel(n, "Changing")]))
}

pub(crate) fn request_id(actions: &[ResponderAction]) -> PeRequestId {
    chunks_of(actions)[0].1.request_id()
}

pub(crate) fn decode(resource: impl Into<PeResource>, text: &str) -> Result<PeData, PeDataError> {
    PeData::decode(resource, &json(text))
}

pub(crate) fn ok(resource: impl Into<PeResource>, text: &str) -> PeData {
    decode(resource, text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

pub(crate) fn fails(resource: impl Into<PeResource>, text: &str) -> PeDataError {
    match decode(resource, text) {
        Err(error) => error,
        Ok(data) => panic!("{text} was read as {data:?}"),
    }
}

/// The data written and read again is the data, and its JSON is `text`'s.
pub(crate) fn round_trips(resource: impl Into<PeResource>, text: &str) -> PeData {
    let resource = resource.into();
    let data = ok(resource.clone(), text);
    assert_eq!(data.to_json(), Some(json(text)), "{text}");
    assert_eq!(
        PeData::decode(resource, &data.to_json().unwrap()),
        Ok(data.clone())
    );
    data
}

pub(crate) fn entry_of(resource: StandardResource) -> ResourceEntry {
    ResourceEntry::standard(resource).build().unwrap()
}

pub(crate) fn programs(n: u8) -> PeData {
    PeData::ProgramList(EntryList::new(vec![crate::testing::program(n)]))
}

/// A Responder and a Get-and-Set Initiator of the transaction layer, without the
/// checks of the ResourceList: what the Responder does with a request it should
/// refuse.
pub(crate) struct Raw {
    pub(crate) init: PeInitiator,
    pub(crate) resp: ResourceResponder,
    pub(crate) store: ResourceStore,
    pub(crate) now: Instant,
}

impl Raw {
    pub(crate) fn new() -> Self {
        let now = Instant::now();
        let mut actions = Vec::new();
        let init = PeInitiator::new(
            Muid::new(OURS).unwrap(),
            Muid::new(PEER).unwrap(),
            initiator_settings(256),
            now,
            &mut actions,
        );
        let mut resp = ResourceResponder::new(Muid::new(PEER).unwrap(), responder_settings());
        resp.accept(Muid::new(OURS).unwrap(), MaxSysexSize::new(256).unwrap());
        let mut raw = Self {
            init,
            resp,
            store: store(),
            now,
        };
        raw.pump(actions);
        raw
    }

    pub(crate) fn pump(&mut self, actions: Vec<PeAction>) -> Vec<PeAction> {
        let mut seen = Vec::new();
        let mut queue: VecDeque<PeAction> = actions.into();
        while let Some(action) = queue.pop_front() {
            match action {
                PeAction::Send(message) => {
                    for reply in collected(|out| {
                        self.resp.on_message(
                            &mut self.store,
                            &Decoded::Message(message),
                            self.now,
                            out,
                        )
                    }) {
                        if let ResponderAction::Send(m) = reply {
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

    pub(crate) fn outcome(&mut self, call: PeCall) -> PeOutcome {
        let (_, actions) = collected(|out| self.init.start(call, self.now, out)).unwrap();
        let seen = self.pump(actions);
        seen.into_iter()
            .find_map(|a| match a {
                PeAction::Finished { outcome, .. } => Some(outcome),
                _ => None,
            })
            .expect("the request ended")
    }

    pub(crate) fn status(&mut self, call: PeCall) -> PeStatus {
        match self.outcome(call) {
            PeOutcome::Success(r) | PeOutcome::Retry(r) | PeOutcome::Failed(r) => r.status(),
            other => panic!("{other:?}"),
        }
    }
}

pub(crate) fn pe_get(name: &str) -> PeGet {
    PeGet::new(ResourceName::new(name).unwrap())
}

/// A Get of `resource` as the Responder's store holds it: in the first encoding its
/// entry lists, with `entry_id` as the `resId`.
pub(crate) fn pe_get_of(entry: &ResourceEntry, entry_id: Option<&str>) -> PeGet {
    let mut get = pe_get(entry.resource().as_str());
    get.res_id = entry_id.and_then(ResourceId::new);
    get.encoding = entry.encodings()[0];
    get
}

/// The ResourceList a Responder answers a Get of it with, read off the wire.
pub(crate) fn resource_list_on_the_wire(raw: &mut Raw) -> PeResourceList {
    let PeOutcome::Success(response) = raw.outcome(PeCall::Get(pe_get("ResourceList"))) else {
        panic!("ResourceList was not answered");
    };
    let body = PeJson::try_from(response.body.as_slice()).unwrap();
    match PeData::decode(StandardResource::ResourceList, &body) {
        Ok(PeData::ResourceList(list)) => list,
        other => panic!("{other:?}"),
    }
}

/// The `resId` of the one entry the test store holds of each Resource that has them.
pub(crate) fn entry_id_of(resource: &PeResource) -> Option<&'static str> {
    match resource.as_str() {
        "ProgramList" => Some("general"),
        "X-ProgramEdit" => Some("abcd"),
        _ => None,
    }
}

/// A signal of the Initiator about a transaction of the Responder's.
pub(crate) fn signal_message(transaction: PeTransaction, signal: PeSignal) -> Decoded {
    let header = CiHeader::new(Muid::new(OURS).unwrap());
    let destination = Muid::new(PEER).unwrap();
    from_initiator(match signal.answer(transaction) {
        PeAnswer::Ack(ack) => CiMessage::Ack {
            header,
            destination,
            ack,
        },
        PeAnswer::Nak(nak) => CiMessage::Nak {
            header,
            destination,
            nak,
        },
    })
}

/// The Subscription messages among the actions: header and Property Data.
pub(crate) fn updates_of(actions: &[ResponderAction]) -> Vec<(PeSubscription, Vec<u8>)> {
    chunks_of(actions)
        .into_iter()
        .filter(|(kind, _)| *kind == PeMessageKind::SUBSCRIPTION_INQUIRY)
        .filter_map(|(_, chunk)| match header_of(&chunk) {
            PeHeader::Subscription(s) => Some((s, chunk.data().to_vec())),
            _ => None,
        })
        .collect()
}

pub(crate) fn subscribed_link(
    requests: u8,
    resource: impl Into<PeResource>,
    res_id: Option<&str>,
) -> (Link, ResourceTarget) {
    let resource = resource.into();
    let mut link = Link::taking(store(), 256, requests);
    let encoding = if resource == custom("X-Blob") {
        PeEncoding::Mcoded7
    } else {
        PeEncoding::Ascii
    };
    let target = match res_id {
        Some(i) => entry_target(resource, i),
        None => crate::testing::target(resource),
    };
    let made = collected(|out| {
        link.init.subscribe(
            &ResourceGet::new(target.clone()).encoded(encoding),
            link.now,
            out,
        )
    });
    link.call(made);
    assert_eq!(link.resp.subscriptions().count(), 1);
    (link, target)
}

pub(crate) fn flow_get(resource: &str) -> PeHeader {
    let mut request = tutti_midi_ci::PeRequest::new(ResourceName::new(resource).unwrap());
    request.flow_control = PeFlowControl::On;
    PeHeader::Request(request)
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
    let held: Vec<_> = link.init.subscriptions().map(|(i, ..)| i).collect();
    assert_eq!(answered, held);
}

/// A reply of the Initiator to a Subscription message of the Responder's.
pub(crate) fn reply_to_update(
    link: &mut Link,
    id: PeRequestId,
    status: PeStatus,
) -> Vec<ResponderAction> {
    let chunks = split_message(
        id,
        &PeHeader::Reply(PeReply::new(status)),
        &[],
        MaxSysexSize::new(256).unwrap(),
    )
    .unwrap();
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend(collected(|out| {
            link.resp.on_message(
                &mut link.store,
                &pe_message(PeCiMessage::Chunk {
                    kind: PeMessageKind::SUBSCRIPTION_REPLY,
                    chunk,
                }),
                link.now,
                out,
            )
        }));
    }
    out
}

pub(crate) fn custom_or_standard(name: &str) -> PeResource {
    PeResource::from_name(&tutti_midi_ci::ResourceName::new(name).unwrap())
}

pub(crate) fn selector_channels() -> &'static str {
    r#"[{"channel":1,"bankPC":[0,1,120],"title":"Piano","links":[
        {"resource":"X-AudioOutList","resId":"ch1","role":"selectorAction","title":"Stereo Main",
         "selectedProperty":"output","actionResource":"X-Output","actionResId":"ch1"}]}]"#
}
