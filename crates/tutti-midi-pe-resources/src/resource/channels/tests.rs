//! Tests of the resource channels.

use crate::testing::*;
use crate::*;
use tutti_midi_ci::PeJson;
use tutti_units::OutOfRange;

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
