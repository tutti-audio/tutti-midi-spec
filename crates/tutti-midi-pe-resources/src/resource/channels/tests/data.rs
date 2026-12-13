//! Tests of the resource channels.

use crate::cache::PeCacheScope;
use crate::resource::state::StateDevice;
use crate::testing::*;
use crate::*;
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::time::Duration;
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
use tutti_midi_ci::PE_TIMEOUT;
use tutti_midi_ci::PartialError;
use tutti_midi_ci::PartialUpdate;
use tutti_midi_ci::PartialValue;
use tutti_midi_ci::PeAction;
use tutti_midi_ci::PeAnswer;
use tutti_midi_ci::PeCall;
use tutti_midi_ci::PeCapabilities;
use tutti_midi_ci::PeChunk;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeEncoding;
use tutti_midi_ci::PeEndedBy;
use tutti_midi_ci::PeExtra;
use tutti_midi_ci::PeExtraError;
use tutti_midi_ci::PeFlowControl;
use tutti_midi_ci::PeGet;
use tutti_midi_ci::PeHeader;
use tutti_midi_ci::PeInitiator;
use tutti_midi_ci::PeJson;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeObject;
use tutti_midi_ci::PeOutcome;
use tutti_midi_ci::PePage;
use tutti_midi_ci::PeReassemblyLimits;
use tutti_midi_ci::PeReply;
use tutti_midi_ci::PeRequestId;
use tutti_midi_ci::PeSet;
use tutti_midi_ci::PeSetScope;
use tutti_midi_ci::PeSettings;
use tutti_midi_ci::PeSignal;
use tutti_midi_ci::PeStatus;
use tutti_midi_ci::PeSubscription;
use tutti_midi_ci::PeTerminator;
use tutti_midi_ci::PeTextError;
use tutti_midi_ci::PeTransaction;
use tutti_midi_ci::PeUpdateCommand;
use tutti_midi_ci::PropertyNameError;
use tutti_midi_ci::ResourceId;
use tutti_midi_ci::ResourceName;
use tutti_midi_ci::SimultaneousRequests;
use tutti_midi_ci::StreamLimit;
use tutti_midi_ci::SubscribeId;
use tutti_midi_ci::TimeoutWait;
use tutti_midi_ci::UnlistedTextError;
use tutti_midi_ci::split_message;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_test_support::collected;
use tutti_ump::Bank;
use tutti_ump::ControlValue;
use tutti_ump::ControllerNumber;
use tutti_ump::Field;
use tutti_ump::ManufacturerBytesError;
use tutti_ump::ManufacturerId;
use tutti_ump::MidiChannel;
use tutti_ump::Nrpn;
use tutti_ump::RegisteredPerNoteController;
use tutti_ump::Rpn;
use tutti_ump::U7;
use tutti_units::Losses;
use tutti_units::OutOfRange;
use web_time::Instant;

// M2-105 §4.3 Table 11: ChannelList, with the Channel, Program name and Bank and
// Program Change of each entry.
#[test]
fn channel_list_reads_table_11() {
    let text = r#"[{"title":"Lead","channel":1,"programTitle":"Piano + Strings","bankPC":[1,0,76]},
        {"title":"Drums","channel":10,"programTitle":"GM2 Jazz Drum Set","bankPC":[0,0,33]}]"#;
    let PeData::ChannelList(list) = round_trips(StandardResource::ChannelList, text) else {
        panic!("not ChannelList");
    };
    let first = &list.as_slice()[0];
    assert_eq!(first.channel.get(), 1);
    let bank_program = first.bank_program.unwrap();
    assert_eq!(
        [
            bank_program.bank.msb.get(),
            bank_program.bank.lsb.get(),
            bank_program.program.get()
        ],
        [1, 0, 76]
    );
    assert_eq!(list.as_slice()[1].channel.get(), 10);
}

// M2-105 Table 10: `channel` is 1 to 256, across the Groups of a Function Block.
#[test]
fn a_channel_number_is_1_to_256() {
    let entry = |n: i64| format!(r#"[{{"title":"T","channel":{n}}}]"#);
    assert!(decode(StandardResource::ChannelList, &entry(1)).is_ok());
    assert!(decode(StandardResource::ChannelList, &entry(256)).is_ok());
    assert!(decode(StandardResource::ChannelList, &entry(0)).is_err());
    assert!(decode(StandardResource::ChannelList, &entry(257)).is_err());
    assert_eq!(
        fails(StandardResource::ChannelList, r#"[{"channel":1}]"#).fault,
        PeDataValueError::Missing
    );
}

// M2-105 §4.6.2 Table 15 option A: a Mode 4 Cluster that starts on the Basic
// Channel.
#[test]
fn a_cluster_reads_its_start_length_and_mode() {
    let text = r#"[{"title":"Mode 4 Device Option A","channel":3,"clusterChannelStart":3,
        "clusterLength":6,"clusterMidiMode":4,"programTitle":"Church Organ 1","bankPC":[2,0,1]}]"#;
    let PeData::ChannelList(list) = round_trips(StandardResource::ChannelList, text) else {
        panic!("not ChannelList");
    };
    let cluster = list.as_slice()[0].cluster.unwrap();
    assert_eq!(cluster.start.get(), 3);
    assert_eq!(cluster.length.get(), 6);
    assert_eq!(cluster.mode, PeMidiMode::OmniOffMono);
    assert_eq!(cluster.kind, ClusterKind::Other);
}

// M2-105 §4.6.4 Table 18: an MPE zone is a Cluster of kind `mpe1`, in the default
// Mode 3, so `clusterMidiMode` is not written.
#[test]
fn a_cluster_has_the_defaults_of_table_10() {
    let text = r#"[{"title":"MPE Lower Zone Mode 3","channel":1,"programTitle":"MPE Synth",
        "bankPC":[2,0,1],"clusterChannelStart":2,"clusterLength":6,"clusterType":"mpe1"}]"#;
    let PeData::ChannelList(list) = round_trips(StandardResource::ChannelList, text) else {
        panic!("not ChannelList");
    };
    let cluster = list.as_slice()[0].cluster.unwrap();
    assert_eq!(cluster.kind, ClusterKind::Mpe1);
    assert_eq!(cluster.mode, PeMidiMode::OmniOffPoly);
}

// M2-105 Table 10: a Cluster has a start and a length, and a mode or a type needs a
// Cluster; the range of each is the table's.
#[test]
fn a_half_cluster_is_refused() {
    for bad in [
        r#"[{"title":"T","channel":1,"clusterChannelStart":2}]"#,
        r#"[{"title":"T","channel":1,"clusterLength":2}]"#,
        r#"[{"title":"T","channel":1,"clusterMidiMode":4}]"#,
        r#"[{"title":"T","channel":1,"clusterType":"mpe1"}]"#,
        r#"[{"title":"T","channel":1,"clusterChannelStart":2,"clusterLength":2,"clusterMidiMode":5}]"#,
        r#"[{"title":"T","channel":1,"clusterChannelStart":2,"clusterLength":2,"clusterType":"mpe2"}]"#,
    ] {
        assert!(decode(StandardResource::ChannelList, bad).is_err(), "{bad}");
    }
}

// M2-105 §4.5.2 Table 13: the links of a Channel to the ProgramList collections,
// each with the `resId` that selects it.
#[test]
fn channel_links_name_program_collections() {
    let text = r#"[{"title":"Lead","channel":1,"programTitle":"Piano + Strings","bankPC":[1,0,76],
        "links":[{"resource":"ProgramList","resId":"presets","title":"Factory Presets"},
        {"resource":"ProgramList","resId":"user1","title":"User Programs"}]}]"#;
    let PeData::ChannelList(list) = round_trips(StandardResource::ChannelList, text) else {
        panic!("not ChannelList");
    };
    let links = &list.as_slice()[0].links;
    assert_eq!(links[0].resource, StandardResource::ProgramList);
    assert_eq!(links[0].res_id, Some(id("presets")));
    assert_eq!(links[1].title.as_deref(), Some("User Programs"));
}

// M2-117 §3.4.1 Table 17: a link has a `role`, `cluster` among them, of at most 32
// characters (M2-103 Table 64).
#[test]
fn a_link_role_is_at_most_32_characters() {
    let link = |role: &str| {
        format!(
            r#"[{{"title":"T","channel":1,"links":[{{"resource":"ChCtrlList","resId":"m","role":"{role}"}}]}}]"#
        )
    };
    assert!(decode(StandardResource::ChannelList, &link("cluster")).is_ok());
    assert!(decode(StandardResource::ChannelList, &link(&"r".repeat(32))).is_ok());
    assert!(decode(StandardResource::ChannelList, &link(&"r".repeat(33))).is_err());
}

// M2-103 §14.3 Table 84, M2-107 §2.4, M2-106 §3.4: an entry is written without the
// properties that have their defaults, and a default is the Resource's own.
/// Spec: m2-103/14.3#2
#[test]
fn a_default_entry_is_minimal() {
    let minimal = |resource: StandardResource| {
        ResourceEntry::standard(resource)
            .build()
            .unwrap()
            .to_json()
            .encode()
    };
    assert_eq!(
        minimal(StandardResource::ChannelList),
        br#"{"resource":"ChannelList"}"#
    );
    // ProgramList paginates and needs a resId by default; CurrentMode can be set.
    assert_eq!(
        minimal(StandardResource::ProgramList),
        br#"{"resource":"ProgramList"}"#
    );
    assert_eq!(
        minimal(StandardResource::CurrentMode),
        br#"{"resource":"CurrentMode"}"#
    );
    let programs = ResourceEntry::standard(StandardResource::ProgramList)
        .build()
        .unwrap();
    assert!(programs.can_paginate() && programs.require_res_id());
    let mode = ResourceEntry::standard(StandardResource::CurrentMode)
        .build()
        .unwrap();
    assert_eq!(mode.can_set(), CanSet::Full);
    let subscribable = ResourceEntry::standard(StandardResource::ChannelList)
        .can_subscribe(true)
        .build()
        .unwrap();
    assert_eq!(
        subscribable.to_json().encode(),
        br#"{"resource":"ChannelList","canSubscribe":true}"#
    );
}

// M2-103 §14.3: canGet, canSet, requireResId and canPaginate keep their defaults on a
// Resource an AMEI/MMA specification defines: the entry builder of one has no setter
// for them, and an entry a peer sent that declares another value is refused.
/// Spec: m2-103/14.3#3, m2-103/14.4#1
#[test]
fn a_standard_resource_keeps_its_defaults() {
    let entry = ResourceEntry::standard;
    let received = |text: &str| ResourceEntry::from_json(&json(text));
    for text in [
        r#"{"resource":"ChannelList","canSet":"full"}"#,
        r#"{"resource":"LocalOn","canSet":"none"}"#,
        r#"{"resource":"ChannelList","canGet":false}"#,
        r#"{"resource":"ChannelList","requireResId":true}"#,
        r#"{"resource":"ProgramList","canPaginate":false}"#,
        r#"{"resource":"ChannelList","canPaginate":true}"#,
    ] {
        let refused = received(text);
        assert!(
            matches!(
                &refused,
                Err(PeDataError {
                    fault: PeDataValueError::NotValid(InvalidValueError::Entry(
                        EntryError::NotOverridable { .. }
                    )),
                    ..
                })
            ),
            "{text}: {refused:?}"
        );
    }
    // The default itself is no override.
    assert!(received(r#"{"resource":"LocalOn","canSet":"full"}"#).is_ok());
    // Every standard Resource: each of the four flags stated as other than its
    // default is refused naming the property, and stated as its default is taken.
    for resource in StandardResource::ALL {
        let d = resource.defaults();
        let can_set = |c: CanSet| format!(r#""canSet":"{}""#, c.as_str());
        let other_set = if d.can_set == CanSet::None {
            CanSet::Full
        } else {
            CanSet::None
        };
        let flags = [
            (
                "canGet",
                format!(r#""canGet":{}"#, d.can_get),
                format!(r#""canGet":{}"#, !d.can_get),
            ),
            ("canSet", can_set(d.can_set), can_set(other_set)),
            (
                "requireResId",
                format!(r#""requireResId":{}"#, d.require_res_id),
                format!(r#""requireResId":{}"#, !d.require_res_id),
            ),
            (
                "canPaginate",
                format!(r#""canPaginate":{}"#, d.can_paginate),
                format!(r#""canPaginate":{}"#, !d.can_paginate),
            ),
        ];
        for (property, restated, flipped) in flags {
            let entry = |flag: &str| {
                ResourceEntry::from_json(&json(&format!(
                    r#"{{"resource":"{}",{flag}}}"#,
                    resource.as_str()
                )))
            };
            let refused = entry(&flipped);
            let Err(PeDataError {
                fault:
                    PeDataValueError::NotValid(InvalidValueError::Entry(EntryError::NotOverridable {
                        property: named,
                        ..
                    })),
                ..
            }) = &refused
            else {
                panic!("{resource} {flipped}: {refused:?}");
            };
            assert_eq!(*named, property, "{resource}");
            let taken = entry(&restated);
            assert!(taken.is_ok(), "{resource} {restated}: {taken:?}");
        }
    }
    // What the spec lets an entry declare is open.
    assert!(
        entry(StandardResource::ChannelList)
            .fc_on_get(true)
            .build()
            .is_ok()
    );
    assert!(
        entry(StandardResource::ChannelList)
            .encodings(vec![PeEncoding::Ascii, PeEncoding::ZlibMcoded7])
            .build()
            .is_ok()
    );
    // In a ResourceList the same rule holds.
    assert!(
        decode(
            StandardResource::ResourceList,
            r#"[{"resource":"ChannelList","canSet":"full"}]"#
        )
        .is_err()
    );
}

// M2-103 §14.5 Table 90, §14.3 Table 85: columns of properties and of links.
#[test]
fn columns_name_a_property_or_a_link() {
    let text = r#"[{"resource":"ChannelList","canSubscribe":true,"columns":[
        {"property":"channel","title":"MIDI Channel"},{"property":"programTitle","title":"Program Name"},
        {"link":"ProgramList","title":"Program List"}]}]"#;
    let PeData::ResourceList(list) = round_trips(StandardResource::ResourceList, text) else {
        panic!("not ResourceList");
    };
    let columns = list.as_slice()[0].columns();
    assert_eq!(columns.len(), 3);
    assert_eq!(
        columns[2].source,
        ColumnSource::Link(StandardResource::ProgramList.into())
    );
    for bad in [
        r#"{"title":"x"}"#,
        r#"{"property":"a","link":"B"}"#,
        r#"{"property":"not a name"}"#,
    ] {
        let text = format!(r#"[{{"resource":"ChannelList","columns":[{bad}]}}]"#);
        assert!(
            decode(StandardResource::ResourceList, &text).is_err(),
            "{text}"
        );
    }
}

/// Spec: m2-105/4.3#2
#[test]
fn a_channel_fault_carries_the_function_block_channel_error() {
    let error = fails(
        StandardResource::ChannelList,
        r#"[{"title":"A","channel":257}]"#,
    );
    assert_eq!(
        error.fault,
        PeDataValueError::NotValid(InvalidValueError::FunctionBlockChannel(OutOfRange::<
            PeChannel,
        >(257)))
    );
}

// M2-103 §8.6.1: a list object holds plain values and arrays of plain values or
// strings, never a nested object; an `x-` property is no exception, read or inserted.
/// Spec: m2-103/8.6.1#3
#[test]
fn a_list_object_extension_holds_no_nested_object() {
    let entry = |extra: &str| format!(r#"[{{"title":"T","channel":1,{extra}}}]"#);
    let decode = |extra: &str| PeData::decode(StandardResource::ChannelList, &json(&entry(extra)));
    for plain in [
        r#""x-s":"a""#,
        r#""x-n":null"#,
        r#""x-a":[1,"b",true,null]"#,
        r#""x-e":[]"#,
    ] {
        assert!(decode(plain).is_ok(), "{plain}");
    }
    for nested in [
        r#""x-obj":{"a":1}"#,
        r#""x-arrobj":[{"a":1}]"#,
        r#""x-arrarr":[[1]]"#,
    ] {
        assert!(
            matches!(
                decode(nested),
                Err(PeDataError {
                    fault: PeDataValueError::NotValid(InvalidValueError::Extension(
                        ExtensionError::Nested
                    )),
                    ..
                })
            ),
            "{nested}"
        );
    }
    let name = tutti_midi_ci::PropertyName::new("x-obj").unwrap();
    let mut extensions = PeExtensions::default();
    assert_eq!(
        extensions.insert(name.clone(), json(r#"{"a":1}"#)),
        Err(ExtensionError::Nested)
    );
    assert_eq!(
        extensions.insert(name, json(r#"[{"a":1}]"#)),
        Err(ExtensionError::Nested)
    );
    assert!(extensions.is_empty());
}

// M2-103 §13.1.2: the options of a selector Link are a List Resource.
/// Spec: m2-103/13.1.2#5
#[test]
fn a_selector_link_needs_a_list_resource_for_its_options() {
    let entry = |resource: &str| {
        format!(
            r#"[{{"title":"T","channel":1,"links":[{{"resource":"{resource}","role":"selectorAction",
            "actionResource":"X-Set","selectedProperty":"value"}}]}}]"#
        )
    };
    let decode =
        |resource: &str| PeData::decode(StandardResource::ChannelList, &json(&entry(resource)));
    assert!(decode("X-OptionList").is_ok());
    assert!(matches!(
        decode("X-Options"),
        Err(PeDataError {
            fault: PeDataValueError::NotValid(InvalidValueError::NotAListResource),
            ..
        })
    ));
}

// M2-103 §6.1: a number in Property Data is decimal too: the writer writes the
// numbers of a Resource as decimal digits and a hexadecimal literal is not JSON.
/// Spec: m2-103/6.1#4
#[test]
fn a_property_data_number_is_written_and_read_in_decimal() {
    let data = ok(
        StandardResource::ChannelList,
        r#"[{"title":"T","channel":10,"bankPC":[125,0,127]}]"#,
    );
    let written = String::from_utf8(data.to_json().unwrap().encode()).unwrap();
    assert!(written.contains(r#""channel":10"#), "{written}");
    assert!(written.contains("[125,0,127]"), "{written}");
    assert!(
        !written.contains("0x") && !written.contains("0X"),
        "{written}"
    );
    for hex in ["0x0A", "0X0a", "0Ah", "$0A"] {
        let text = format!(r#"[{{"title":"T","channel":{hex}}}]"#);
        assert!(PeJson::try_from(text.as_bytes()).is_err(), "{text}");
    }
    assert_eq!(PeJson::Integer(0x7D).encode(), b"125");
    assert_eq!(PeJson::Integer(-0x10).encode(), b"-16");
}
