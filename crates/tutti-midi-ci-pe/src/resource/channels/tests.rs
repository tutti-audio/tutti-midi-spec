//! Tests of the resource channels.

use crate::property::InvalidValueError;
use crate::resource::Defined;
use crate::resource::channels;
use crate::resource::channels::ChannelPlacement;
use crate::resource::channels::Cluster;
use crate::resource::channels::ClusterRuleError;
use crate::resource::channels::ClusterType;
use crate::resource::channels::Entry;
use crate::resource::list::EntryList;
mod data;

use crate::header;
use crate::testing::*;
use crate::*;
use tutti_midi1::channel_mode;
use tutti_units::OutOfRange;

// M2-105 §4.3 Table 11: ChannelList, with the Channel, Program name and Bank and
// Program Change of each entry.
#[test]
fn channel_list_reads_table_11() {
    let text = r#"[{"title":"Lead","channel":1,"programTitle":"Piano + Strings","bankPC":[1,0,76]},
        {"title":"Drums","channel":10,"programTitle":"GM2 Jazz Drum Set","bankPC":[0,0,33]}]"#;
    let crate::property::Data::ChannelList(list) = round_trips(Defined::ChannelList, text) else {
        panic!("not ChannelList");
    };
    let first = &list.as_slice()[0];
    assert_eq!(first.channel.get(), 1);
    let bank_pc = first.bank_pc.unwrap();
    assert_eq!(
        [
            bank_pc.bank.msb.get(),
            bank_pc.bank.lsb.get(),
            bank_pc.program.get()
        ],
        [1, 0, 76]
    );
    assert_eq!(list.as_slice()[1].channel.get(), 10);
}

// M2-105 Table 10: `channel` is 1 to 256, across the Groups of a Function Block.
#[test]
fn a_channel_number_is_1_to_256() {
    let entry = |n: i64| format!(r#"[{{"title":"T","channel":{n}}}]"#);
    assert!(decode(Defined::ChannelList, &entry(1)).is_ok());
    assert!(decode(Defined::ChannelList, &entry(256)).is_ok());
    assert!(decode(Defined::ChannelList, &entry(0)).is_err());
    assert!(decode(Defined::ChannelList, &entry(257)).is_err());
    assert_eq!(
        fails(Defined::ChannelList, r#"[{"channel":1}]"#).fault,
        property::ValueError::Missing
    );
}

/// Spec: m2-117/3.4.1#1
// M2-105 §4.6.2 Table 15 option A: a Mode 4 Cluster that starts on the Basic
// Channel.
#[test]
fn a_cluster_reads_its_start_length_and_mode() {
    let text = r#"[{"title":"Mode 4 Device Option A","channel":3,"clusterChannelStart":3,
        "clusterLength":6,"clusterMidiMode":4,"programTitle":"Church Organ 1","bankPC":[2,0,1]}]"#;
    let crate::property::Data::ChannelList(list) = round_trips(Defined::ChannelList, text) else {
        panic!("not ChannelList");
    };
    let cluster = list.as_slice()[0].cluster.unwrap();
    assert_eq!(cluster.cluster_channel_start.get(), 3);
    assert_eq!(cluster.cluster_length.get(), 6);
    assert_eq!(cluster.cluster_midi_mode, channel_mode::Mode::OmniOffMono);
    assert_eq!(cluster.cluster_type, ClusterType::Other);
}

// M2-105 §4.6.4 Table 18: an MPE zone is a Cluster of kind `mpe1`, in the default
// Mode 3, so `clusterMidiMode` is not written.
#[test]
fn a_cluster_has_the_defaults_of_table_10() {
    let text = r#"[{"title":"MPE Lower Zone Mode 3","channel":1,"programTitle":"MPE Synth",
        "bankPC":[2,0,1],"clusterChannelStart":2,"clusterLength":6,"clusterType":"mpe1"}]"#;
    let crate::property::Data::ChannelList(list) = round_trips(Defined::ChannelList, text) else {
        panic!("not ChannelList");
    };
    let cluster = list.as_slice()[0].cluster.unwrap();
    assert_eq!(cluster.cluster_type, ClusterType::Mpe1);
    assert_eq!(cluster.cluster_midi_mode, channel_mode::Mode::OmniOffPoly);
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
        assert!(decode(Defined::ChannelList, bad).is_err(), "{bad}");
    }
}

/// Spec: m2-103/8.6.1#4, m2-103/13#1, m2-103/13.1#2
// M2-105 §4.5.2 Table 13: the links of a Channel to the ProgramList collections,
// each with the `resId` that selects it.
#[test]
fn channel_links_name_program_collections() {
    let text = r#"[{"title":"Lead","channel":1,"programTitle":"Piano + Strings","bankPC":[1,0,76],
        "links":[{"resource":"ProgramList","resId":"presets","title":"Factory Presets"},
        {"resource":"ProgramList","resId":"user1","title":"User Programs"}]}]"#;
    let crate::property::Data::ChannelList(list) = round_trips(Defined::ChannelList, text) else {
        panic!("not ChannelList");
    };
    let links = &list.as_slice()[0].links;
    assert_eq!(links[0].resource, Defined::ProgramList);
    assert_eq!(links[0].res_id, Some(resource_id("presets")));
    assert_eq!(links[1].title.as_deref(), Some("User Programs"));
}

/// Spec: m2-105/4.3#2
#[test]
fn a_channel_fault_carries_the_function_block_channel_error() {
    let error = fails(Defined::ChannelList, r#"[{"title":"A","channel":257}]"#);
    assert_eq!(
        error.fault,
        property::ValueError::NotValid(InvalidValueError::FunctionBlockChannel(OutOfRange::<
            channels::Channel,
        >(257)))
    );
}

// M2-103 §6.1: a number in Property Data is decimal too: the writer writes the
// numbers of a Resource as decimal digits and a hexadecimal literal is not JSON.
/// Spec: m2-103/6.1#4
#[test]
fn a_property_data_number_is_written_and_read_in_decimal() {
    let data = ok(
        Defined::ChannelList,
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
        assert!(header::Json::try_from(text.as_bytes()).is_err(), "{text}");
    }
    assert_eq!(header::Json::Integer(0x7D).encode(), b"125");
    assert_eq!(header::Json::Integer(-0x10).encode(), b"-16");
}

fn entries(text: &str) -> Vec<Entry> {
    let crate::property::Data::ChannelList(list) = round_trips(Defined::ChannelList, text) else {
        panic!("not ChannelList");
    };
    list.into_vec()
}

// M2-105 §4.4 rule 1, §4.6.1 Table 14: a single Channel has no Cluster, and is a Basic
// Channel (or a Basic and a Manager Channel).
/// Spec: m2-105/4.4#2
#[test]
fn a_single_channel_entry_is_a_basic_channel() {
    let [entry] = &entries(
        r#"[{"title":"Single Channel","channel":4,"programTitle":"Church Organ 1",
        "bankPC":[2,0,1],"links":[{"resource":"ProgramList","resId":"B3"}]}]"#,
    )[..] else {
        panic!("one entry");
    };
    assert_eq!(entry.placement(), ChannelPlacement::Single);
    assert_eq!(entry.basic_channel(), channels::Channel::new(4).unwrap());
    assert_eq!(entry.check_cluster(), Ok(()));
}

// M2-105 §4.4 rule 2, §4.6.2 Tables 15 and 16: a Mode 4 Cluster of 6 Channels from
// Channel 3 has its Basic Channel on the first Channel of the Cluster. The entry's
// `channel` is that Channel (option A), or a Channel outside the Cluster, which may be a
// Global or Manager Channel, before (option B) or after it (option C, Cluster 1 to 6).
/// Spec: m2-105/4.4#1, m2-105/4.4#3, m2-105/4.4#4, m2-105/4.3#3
#[test]
fn a_cluster_entry_is_placed_in_or_beside_its_cluster() {
    let table_15 = |channel: u16| {
        format!(
            r#"[{{"title":"Mode 4 Device","channel":{channel},"clusterChannelStart":3,
            "clusterLength":6,"clusterMidiMode":4,"programTitle":"Church Organ 1",
            "bankPC":[2,0,1]}}]"#
        )
    };
    let a = &entries(&table_15(3))[0];
    let b = &entries(&table_15(2))[0];
    assert_eq!(a.placement(), ChannelPlacement::FirstOfCluster);
    assert_eq!(b.placement(), ChannelPlacement::OutsideCluster);
    let table_16 = &entries(
        r#"[{"title":"Mode 4 Device Option C","channel":16,"clusterChannelStart":1,
        "clusterLength":6,"clusterMidiMode":4,"programTitle":"Guitar 1","bankPC":[2,0,1]}]"#,
    )[0];
    assert_eq!(table_16.placement(), ChannelPlacement::OutsideCluster);
    // Each marks the start of the Cluster as its Basic Channel.
    assert_eq!(a.basic_channel(), channels::Channel::new(3).unwrap());
    assert_eq!(b.basic_channel(), channels::Channel::new(3).unwrap());
    assert_eq!(table_16.basic_channel(), channels::Channel::new(1).unwrap());
    // Channel 5 is a member after the first, and Channel 9, past the Cluster's 3 to 8,
    // is outside it.
    assert_eq!(
        entries(&table_15(5))[0].placement(),
        ChannelPlacement::LaterInCluster
    );
    assert_eq!(
        entries(&table_15(8))[0].placement(),
        ChannelPlacement::LaterInCluster
    );
    assert_eq!(
        entries(&table_15(9))[0].placement(),
        ChannelPlacement::OutsideCluster
    );
    assert_eq!(a.cluster.unwrap().last(), channels::Channel::new(8));
}

// M2-105 §4.6.3 Table 17, §4.6.4 Tables 18 and 19: a MultiChannel Profile device and the
// zones of an MPE device list the Channel outside the Cluster that goes with it.
/// Spec: m2-105/4.4#1, m2-105/4.4#4
#[test]
fn profile_and_mpe_entries_sit_beside_their_clusters() {
    let multichannel_mode_4 = &entries(
        r#"[{"title":"MultiChannel Profile Mode 4","channel":2,"clusterChannelStart":3,
        "clusterLength":6,"clusterMidiMode":4,"clusterType":"profile",
        "programTitle":"6 Manual Organ","bankPC":[2,0,1]}]"#,
    )[0];
    let multichannel_mode_3 = &entries(
        r#"[{"title":"MultiChannel Profile Mode 3","channel":2,"clusterChannelStart":3,
        "clusterLength":6,"clusterType":"profile","programTitle":"6 Manual Organ",
        "bankPC":[2,0,1]}]"#,
    )[0];
    let lower = &entries(
        r#"[{"title":"MPE Lower Zone Mode 3","channel":1,"clusterChannelStart":2,
        "clusterLength":6,"clusterType":"mpe1","programTitle":"MPE Synth","bankPC":[2,0,1]}]"#,
    )[0];
    let upper = &entries(
        r#"[{"title":"MPE Upper Zone Mode 4","channel":16,"clusterChannelStart":10,
        "clusterLength":6,"clusterMidiMode":4,"clusterType":"mpe1",
        "programTitle":"MPE Synth","bankPC":[2,0,1]}]"#,
    )[0];
    for entry in [multichannel_mode_4, multichannel_mode_3, lower, upper] {
        assert_eq!(entry.placement(), ChannelPlacement::OutsideCluster);
        assert_eq!(entry.check_cluster(), Ok(()));
    }
    assert_eq!(
        multichannel_mode_4.basic_channel(),
        channels::Channel::new(3).unwrap()
    );
    assert_eq!(
        multichannel_mode_3.basic_channel(),
        channels::Channel::new(3).unwrap()
    );
    assert_eq!(upper.basic_channel(), channels::Channel::new(10).unwrap());
}

// M2-105 §4.4, §4.6.5 Table 20: a Mode 1 or 2 device declares one entry for a Group, a
// Cluster that spans Channels 1 to 16, on the Basic Channel. Table 20 writes the mode as
// `clusterMode`, which Table 10 does not have; `clusterMidiMode` is its property.
/// Spec: m2-105/4.4#5, m2-105/4.4#6
#[test]
fn a_mode_1_or_2_device_has_one_entry_for_a_group() {
    let table_20 = |mode: &str, start: u16, length: u16| {
        format!(
            r#"[{{"title":"Mode 1 Device","channel":1,"clusterChannelStart":{start},
            "clusterLength":{length},"clusterMidiMode":{mode},"programTitle":"Omni Mode",
            "bankPC":[2,0,1]}}]"#
        )
    };
    // The property as Table 20 prints it is no property of Table 10, and is not read.
    let Ok(crate::property::Data::ChannelList(printed)) = decode(
        Defined::ChannelList,
        r#"[{"title":"Mode 1 Device","channel":1,"clusterChannelStart":1,
        "clusterLength":16,"clusterMode":1,"programTitle":"Omni Mode","bankPC":[2,0,1]}]"#,
    ) else {
        panic!("not ChannelList");
    };
    assert_eq!(
        printed.as_slice()[0].cluster.unwrap().cluster_midi_mode,
        channel_mode::Mode::OmniOffPoly
    );
    let [entry] = &entries(&table_20("1", 1, 16))[..] else {
        panic!("one entry");
    };
    assert_eq!(entry.placement(), ChannelPlacement::FirstOfCluster);
    assert_eq!(entry.basic_channel(), channels::Channel::new(1).unwrap());
    assert_eq!(entry.check_cluster(), Ok(()));
    // The second Group of a block, Mode 2.
    assert_eq!(entries(&table_20("2", 17, 16))[0].check_cluster(), Ok(()));
    let cluster = |mode, start, length| Cluster {
        cluster_midi_mode: mode,
        ..Cluster::new(
            channels::Channel::new(start).unwrap(),
            channels::Channel::new(length).unwrap(),
        )
    };
    // A Cluster of another length, or that starts inside a Group, is not one Group.
    for (start, length) in [(1, 15), (1, 6), (2, 16), (9, 16)] {
        let mut bad = channel(1, "Mode 1");
        bad.cluster = Some(cluster(channel_mode::Mode::OmniOnPoly, start, length));
        assert_eq!(
            bad.check_cluster(),
            Err(ClusterRuleError::NotOneGroup {
                start: channels::Channel::new(start).unwrap(),
                length: channels::Channel::new(length).unwrap()
            }),
            "{start} {length}"
        );
    }
    // A Mode 3 Cluster is no Group's.
    let mode_3 = &entries(
        r#"[{"title":"Mode 3 Device","channel":1,"clusterChannelStart":3,"clusterLength":6}]"#,
    )[0];
    assert_eq!(mode_3.check_cluster(), Ok(()));
    // Two entries for the one Group are refused, and two Groups are not.
    let twice = [table_20("1", 1, 16), table_20("2", 1, 16)]
        .map(|t| entries(&t).remove(0))
        .to_vec();
    let list = EntryList::from(twice);
    assert_eq!(
        list.check_clusters(),
        Err(ClusterRuleError::GroupListedTwice {
            start: channels::Channel::new(1).unwrap()
        })
    );
    let groups = [table_20("1", 1, 16), table_20("1", 17, 16)]
        .map(|t| entries(&t).remove(0))
        .to_vec();
    assert_eq!(EntryList::from(groups).check_clusters(), Ok(()));
}

// M2-105 Table 10: a Cluster is Channels of the Function Block, 1 to 256.
/// Spec: m2-105/4.3#2
#[test]
fn a_cluster_does_not_run_past_channel_256() {
    let cluster = |start, length| {
        Cluster::new(
            channels::Channel::new(start).unwrap(),
            channels::Channel::new(length).unwrap(),
        )
    };
    let mut entry = channel(1, "Long");
    entry.cluster = Some(cluster(251, 7));
    assert_eq!(
        entry.check_cluster(),
        Err(ClusterRuleError::PastLastChannel {
            start: channels::Channel::new(251).unwrap(),
            length: channels::Channel::new(7).unwrap()
        })
    );
    entry.cluster = Some(cluster(250, 7));
    assert_eq!(entry.check_cluster(), Ok(()));
    assert_eq!(cluster(250, 7).last(), channels::Channel::new(256));
    assert_eq!(cluster(251, 7).last(), None);
}
