use super::*;
use crate::data::Binary;
use crate::data::UntypedData;
use crate::fields::BankPc;
use crate::resource::channels;
use crate::resource::device_info;
use crate::resource::programs::ProgramEntry;
use tutti_midi1::channel_mode;

pub(crate) fn json(text: &str) -> header::Json {
    header::Json::try_from(text.as_bytes()).unwrap()
}

pub(crate) fn id(text: &str) -> ResourceId {
    ResourceId::new(text).unwrap()
}

pub(crate) fn text(text: &str) -> fields::Text {
    fields::Text::new(text).unwrap()
}

pub(crate) fn custom_name(name: &str) -> CustomResource {
    CustomResource::new(name).unwrap()
}

/// The entry of the manufacturer Resource `name` with the schema `schema`.
pub(crate) fn custom_entry(name: &str, schema: &str) -> ResourceEntryBuilder<UntypedResource> {
    ResourceEntry::custom(custom_name(name), json(schema))
}

pub(crate) fn custom(name: &str) -> kind::Resource {
    custom_name(name).into()
}

pub(crate) fn target(resource: impl Into<kind::Resource>) -> ResourceTarget {
    ResourceTarget::try_from(resource.into()).unwrap()
}

pub(crate) fn entry_target(resource: impl Into<kind::Resource>, res_id: &str) -> ResourceTarget {
    ResourceTarget::entry(resource, id(res_id)).unwrap()
}

pub(crate) fn get(resource: impl Into<kind::Resource>) -> ResourceGet {
    ResourceGet::new(target(resource))
}

pub(crate) fn pointer(text: &str) -> JsonPointer {
    JsonPointer::new(text).unwrap()
}

pub(crate) fn program(n: u8) -> ProgramEntry {
    ProgramEntry::new(
        text(&format!("Program {n}")),
        BankPc {
            bank: Bank {
                msb: U7::new(0).unwrap(),
                lsb: U7::new(0).unwrap(),
            },
            program: U7::new(n).unwrap(),
        },
    )
}

pub(crate) fn channel(n: u16, title: &str) -> channels::Entry {
    channels::Entry::new(text(title), fields::Channel::new(n).unwrap())
}

pub(crate) fn device_info() -> device_info::Info {
    device_info_table_6()
}

/// M2-105 Table 6's data.
pub(crate) fn device_info_table_6() -> device_info::Info {
    let table_6 = json(
        r#"{"version":"1.0","manufacturerId":[125,0,0],"manufacturer":"Educational Use",
        "familyId":[0,0],"family":"Test Range","modelId":[48,0],"model":"MIDI-CI Test Workbench",
        "versionId":[0,0,1,0],"links":[{"resource":"X-SystemSettings"}]}"#,
    );
    match data::Property::decode(StandardResource::DeviceInfo, &table_6) {
        Ok(data::Property::DeviceInfo(info)) => info,
        other => panic!("{other:?}"),
    }
}

pub(crate) fn program_edit() -> data::Property {
    // M2-103 Table 32.
    data::Property::decode(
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
    store
        .put(None, data::Property::DeviceInfo(device_info()))
        .unwrap();
    store.declare(
        ResourceEntry::standard(StandardResource::ChannelList)
            .can_subscribe(true)
            .fc_on_get(true)
            .encodings(vec![Mutual::Ascii, Mutual::Mcoded7, Mutual::ZlibMcoded7])
            .build()
            .unwrap(),
    );
    store
        .put(
            None,
            data::Property::ChannelList(EntryList::new(vec![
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
            data::Property::ProgramList(EntryList::new((0..7).map(program).collect())),
        )
        .unwrap();
    store.declare(
        ResourceEntry::standard(StandardResource::LocalOn)
            .build()
            .unwrap(),
    );
    store.put(None, data::Property::LocalOn(false)).unwrap();
    store.declare(
        ResourceEntry::standard(StandardResource::ChannelMode)
            .build()
            .unwrap(),
    );
    store
        .put(
            None,
            data::Property::ChannelMode(channel_mode::Mode::OmniOffPoly),
        )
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
            .encodings(vec![Mutual::Mcoded7])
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

pub(crate) fn blob_data(name: &str, bytes: &[u8]) -> data::Property {
    data::Property::Untyped(UntypedData::binary(
        custom_name(name),
        Binary::new(octets(), bytes.to_vec()).unwrap(),
    ))
}

pub(crate) fn initiator_settings(max: u32) -> exchange::Settings {
    initiator_settings_taking(max, 4)
}

/// Settings of an Initiator that takes `requests` Subscription messages at once.
pub(crate) fn initiator_settings_taking(max: u32, requests: u8) -> exchange::Settings {
    exchange::Settings {
        capabilities: Capabilities::new(SimultaneousRequests::new(requests).unwrap()),
        receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize::new(max).unwrap(),
        reassembly: ReassemblyLimits {
            streams: MessageLimit::new(8).unwrap(),
            bytes: BufferLimit::new(1 << 20).unwrap(),
        },
        body_limit: BodyLimit::new(1 << 16).unwrap(),
    }
}

pub(crate) fn responder_settings() -> ResponderSettings {
    ResponderSettings {
        capabilities: Capabilities::new(SimultaneousRequests::new(4).unwrap()),
        reassembly: ReassemblyLimits {
            streams: MessageLimit::new(8).unwrap(),
            bytes: BufferLimit::new(1 << 20).unwrap(),
        },
        body_limit: BodyLimit::new(1 << 16).unwrap(),
        max_subscriptions: 256,
    }
}
