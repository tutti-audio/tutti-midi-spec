use super::*;
use crate::property::NonJson;
use crate::property::OtherData;
use crate::resource::Custom;
use crate::resource::Defined;
use crate::resource::Other;
use crate::resource::channels;
use crate::resource::channels::BankPc;
use crate::resource::device_info;
use crate::resource::list::EntryList;
use crate::resource::program_list;
use crate::resource::resource_list;
use crate::resource::resource_list::CanSet;
use tutti_midi1::channel_mode;

pub(crate) fn json(text: &str) -> header::Json {
    header::Json::try_from(text.as_bytes()).unwrap()
}

pub(crate) fn resource_id(text: &str) -> ResourceId {
    ResourceId::new(text).unwrap()
}

pub(crate) fn text(text: &str) -> property::Text {
    property::Text::new(text).unwrap()
}

pub(crate) fn custom_name(name: &str) -> Custom {
    Custom::new(name).unwrap()
}

/// The entry of the manufacturer Resource `name` with the schema `schema`.
pub(crate) fn custom_entry(name: &str, schema: &str) -> resource_list::EntryBuilder<Other> {
    resource_list::Entry::custom(custom_name(name), json(schema))
}

pub(crate) fn custom(name: &str) -> resource::Resource {
    custom_name(name).into()
}

pub(crate) fn target(resource: impl Into<resource::Resource>) -> inquiry::Target {
    inquiry::Target::try_from(resource.into()).unwrap()
}

pub(crate) fn entry_target(
    resource: impl Into<resource::Resource>,
    res_id: &str,
) -> inquiry::Target {
    inquiry::Target::entry(resource, resource_id(res_id)).unwrap()
}

pub(crate) fn get(resource: impl Into<resource::Resource>) -> inquiry::Get {
    inquiry::Get::new(target(resource))
}

pub(crate) fn pointer(text: &str) -> JsonPointer {
    JsonPointer::new(text).unwrap()
}

pub(crate) fn program(n: u8) -> program_list::Entry {
    program_list::Entry::new(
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
    channels::Entry::new(text(title), channels::Channel::new(n).unwrap())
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
    match property::Data::decode(Defined::DeviceInfo, &table_6) {
        Ok(property::Data::DeviceInfo(info)) => info,
        other => panic!("{other:?}"),
    }
}

pub(crate) fn program_edit() -> property::Data {
    // M2-103 Table 32.
    property::Data::decode(
        custom("X-ProgramEdit"),
        &json(
            r#"{"name":"PIANO 4","lfoSpeed":30,"lfoWaveform":"triangle",
            "pitchEnvelope":{"rates":[94,67,95,60],"levels":[50,50,50,50]}}"#,
        ),
    )
    .unwrap()
}

/// A device with the Resources the tests use.
pub(crate) fn store() -> store::Store {
    let mut store = crate::testing::empty_store();
    store
        .declare(
            resource_list::Entry::standard(Defined::DeviceInfo)
                .build()
                .unwrap(),
        )
        .unwrap();
    store
        .put(None, property::Data::DeviceInfo(device_info()))
        .unwrap();
    store
        .declare(
            resource_list::Entry::standard(Defined::ChannelList)
                .can_subscribe(true)
                .fc_on_get(true)
                .encodings(vec![Mutual::Ascii, Mutual::Mcoded7, Mutual::ZlibMcoded7])
                .build()
                .unwrap(),
        )
        .unwrap();
    store
        .put(
            None,
            property::Data::ChannelList(EntryList::new(vec![
                channel(1, "Lead"),
                channel(10, "Drums"),
            ])),
        )
        .unwrap();
    store
        .declare(
            resource_list::Entry::standard(Defined::ProgramList)
                .build()
                .unwrap(),
        )
        .unwrap();
    store
        .put(
            Some(resource_id("general")),
            property::Data::ProgramList(EntryList::new((0..7).map(program).collect())),
        )
        .unwrap();
    store
        .declare(
            resource_list::Entry::standard(Defined::LocalOn)
                .build()
                .unwrap(),
        )
        .unwrap();
    store.put(None, property::Data::LocalOn(false)).unwrap();
    store
        .declare(
            resource_list::Entry::standard(Defined::ChannelMode)
                .build()
                .unwrap(),
        )
        .unwrap();
    store
        .put(
            None,
            property::Data::ChannelMode(channel_mode::Mode::OmniOffPoly),
        )
        .unwrap();
    store
        .declare(
            custom_entry(
                "X-ProgramEdit",
                r#"{"title":"Program Edit","type":"object"}"#,
            )
            .can_set(CanSet::Partial)
            .require_res_id(true)
            .can_subscribe(true)
            .build()
            .unwrap(),
        )
        .unwrap();
    store
        .put(Some(resource_id("abcd")), program_edit())
        .unwrap();
    for (name, flow) in [("X-Blob", false), ("X-BigBlob", true)] {
        let blob = custom_entry(name, r#"{"title":"Blob"}"#)
            .can_set(CanSet::Full)
            .fc_on_set(flow)
            .can_subscribe(true)
            .media_types(vec![octets()])
            .encodings(vec![Mutual::Mcoded7])
            .build()
            .unwrap();
        store.declare(blob).unwrap();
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

pub(crate) fn blob_data(name: &str, bytes: &[u8]) -> property::Data {
    property::Data::Other(OtherData::binary(
        custom_name(name),
        NonJson::new(octets(), bytes.to_vec()).unwrap(),
    ))
}

pub(crate) fn initiator_settings(max: u32) -> transaction::Settings {
    initiator_settings_taking(max, 4)
}

/// Settings of an Initiator that takes `requests` Subscription messages at once.
pub(crate) fn initiator_settings_taking(max: u32, requests: u8) -> transaction::Settings {
    transaction::Settings {
        capabilities: Capabilities::new(SimultaneousRequests::new(requests).unwrap()),
        receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize::new(max).unwrap(),
        reassembly: ReassemblyLimits {
            streams: MessageLimit::new(8).unwrap(),
            bytes: BufferLimit::new(1 << 20).unwrap(),
        },
        body_limit: BodyLimit::new(1 << 16).unwrap(),
    }
}

pub(crate) fn responder_settings() -> responder::Settings {
    responder::Settings {
        capabilities: Capabilities::new(SimultaneousRequests::new(4).unwrap()),
        reassembly: ReassemblyLimits {
            streams: MessageLimit::new(8).unwrap(),
            bytes: BufferLimit::new(1 << 20).unwrap(),
        },
        body_limit: BodyLimit::new(1 << 16).unwrap(),
        max_subscriptions: 256,
    }
}
