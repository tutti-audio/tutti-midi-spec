//! Tests of the resource simple.

use crate::header;
use crate::testing::*;
use crate::*;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_mode;

// M2-108 §2.2: channel_mode::Mode is 1 to 4: Omni On Poly, Omni On Mono, Omni Off Poly,
// Omni Off Mono.
#[test]
fn channel_mode_is_the_number_of_the_mode() {
    for (n, mode) in [
        (1, channel_mode::Mode::OmniOnPoly),
        (2, channel_mode::Mode::OmniOnMono),
        (3, channel_mode::Mode::OmniOffPoly),
        (4, channel_mode::Mode::OmniOffMono),
    ] {
        let data::Property::ChannelMode(got) =
            round_trips(StandardResource::ChannelMode, &n.to_string())
        else {
            panic!("not channel_mode::Mode");
        };
        assert_eq!(got, mode);
    }
    assert!(decode(StandardResource::ChannelMode, "0").is_err());
    assert!(decode(StandardResource::ChannelMode, "5").is_err());
}

// M2-108 §3.2 and §4.2: the Basic Channels are written 1 to 16, which the 0-based
// MidiChannel holds.
#[test]
fn a_basic_channel_is_written_1_to_16() {
    let data::Property::BasicChannelRx(rx) = round_trips(StandardResource::BasicChannelRx, "1")
    else {
        panic!("not BasicChannelRx");
    };
    assert_eq!(rx, MidiChannel::new(0).unwrap());
    let data::Property::BasicChannelTx(tx) = round_trips(StandardResource::BasicChannelTx, "16")
    else {
        panic!("not BasicChannelTx");
    };
    assert_eq!(tx, MidiChannel::new(15).unwrap());
    for resource in [
        StandardResource::BasicChannelRx,
        StandardResource::BasicChannelTx,
    ] {
        for bad in ["0", "17", "-1", "1.5", "true"] {
            assert!(decode(resource, bad).is_err(), "{bad}");
        }
    }
}

// M2-109 §2.2, M2-112 §2: the Property Data is a boolean.
#[test]
fn local_on_and_external_sync_are_booleans() {
    assert_eq!(
        round_trips(StandardResource::LocalOn, "false"),
        data::Property::LocalOn(false)
    );
    assert_eq!(
        round_trips(StandardResource::ExternalSync, "true"),
        data::Property::ExternalSync(true)
    );
    assert!(decode(StandardResource::LocalOn, "1").is_err());
    assert!(decode(StandardResource::ExternalSync, r#""true""#).is_err());
}

fn entries(text: &str) -> Vec<ResourceEntry> {
    let data::Property::ResourceList(list) = ok(StandardResource::ResourceList, text) else {
        panic!("not ResourceList");
    };
    list.as_slice().to_vec()
}

/// The entry the spec's example `text` of a standard Resource reads as, whose every
/// property but the `schema` is the Resource's default (M2-103 §14.3).
fn full_default_entry(resource: StandardResource, text: &str) -> ResourceEntry {
    let [entry] = &entries(text)[..] else {
        panic!("one entry");
    };
    let bare = ResourceEntry::standard(resource).build().unwrap();
    assert_eq!(
        (entry.can_get(), entry.can_set(), entry.can_subscribe()),
        (bare.can_get(), bare.can_set(), bare.can_subscribe())
    );
    assert_eq!(entry.require_res_id(), bare.require_res_id());
    assert!(entry.schema().is_some());
    entry.clone()
}

// M2-108 §2.3, §3.4, §4.4, M2-109 §2.4, M2-112 §2.3: the minimal entry of each Simple
// Resource in the ResourceList is its name alone, and reads as the Resource's defaults.
/// Spec: m2-112/2.3#2
#[test]
fn a_minimal_entry_reads_as_the_defaults_of_the_simple_resource() {
    for resource in [
        StandardResource::ChannelMode,
        StandardResource::BasicChannelRx,
        StandardResource::BasicChannelTx,
        StandardResource::LocalOn,
        StandardResource::ExternalSync,
    ] {
        let text = format!(r#"[{{"resource": "{resource}"}}]"#);
        assert_eq!(
            entries(&text),
            [ResourceEntry::standard(resource).build().unwrap()]
        );
    }
}

// M2-108 §2.3, the full example with default settings: Get only (`canSet` is what the
// table writes as "no", which M2-103 Table 79 spells `none`), a number from 1 to 4.
#[test]
fn the_full_channel_mode_entry_is_read_only_with_a_1_to_4_schema() {
    let example = r#"[{
        "resource": "ChannelMode",
        "canGet": true,
        "canSet": "none",
        "canSubscribe": false,
        "requireResId": false,
        "schema": {
            "title": "Channel Mode",
            "type": "number",
            "min": 1,
            "max": 4,
            "multipleOf": 1,
            "description": "This is the Channel Mode value. It is one of the following values:\n1 = Mode 1 Omni On Poly\n2 = Mode 2 Omni On Mono\n3 = Mode 3 Omni Off Poly\n4 = Mode 4 Omni Off Mono"
        }
    }]"#;
    let entry = full_default_entry(StandardResource::ChannelMode, example);
    assert_eq!(entry.can_set(), CanSet::None);
    let schema = entry.schema().unwrap();
    assert_eq!(
        schema.as_object().unwrap().get("min"),
        Some(&header::Json::Integer(1))
    );
    assert_eq!(
        schema.as_object().unwrap().get("max"),
        Some(&header::Json::Integer(4))
    );
    // The word the table prints is no `canSet` value.
    let printed = example.replace(r#""canSet": "none""#, r#""canSet": "no""#);
    assert!(decode(StandardResource::ResourceList, &printed).is_err());
}

// M2-108 §3.4 and §4.4, the full examples with default settings: Get and a Full Set, a
// number from 1 to 16 (the BasicChannelTx table keeps the title "Basic Channel Receive").
#[test]
fn the_full_basic_channel_entries_are_settable_with_a_1_to_16_schema() {
    for (resource, title) in [
        (StandardResource::BasicChannelRx, "Basic Channel Receive"),
        (StandardResource::BasicChannelTx, "Basic Channel Receive"),
    ] {
        let example = format!(
            r#"[{{
            "resource": "{resource}",
            "canGet": true,
            "canSet": "full",
            "canSubscribe": false,
            "requireResId": false,
            "schema": {{
                "title": "{title}",
                "type": "number",
                "min": 1,
                "max": 16,
                "multipleOf": 1
            }}
        }}]"#
        );
        let entry = full_default_entry(resource, &example);
        assert_eq!(entry.can_set(), CanSet::Full);
        let schema = entry.schema().unwrap().as_object().unwrap().clone();
        assert_eq!(schema.get("max"), Some(&header::Json::Integer(16)));
        // The 1 to 16 of the schema is what the data holds.
        assert!(decode(resource, "16").is_ok());
        assert!(decode(resource, "17").is_err());
    }
}

// M2-109 §2.4 and M2-112 §2.3, the full examples with default settings: Get and a Full
// Set of a boolean.
/// Spec: m2-112/2.3#2
#[test]
fn the_full_local_on_and_external_sync_entries_are_settable_booleans() {
    let local_on = r#"[{
        "resource": "LocalOn",
        "canGet": true,
        "canSet": "full",
        "canSubscribe": false,
        "requireResId": false,
        "schema": {
            "title": "LocalOn",
            "type": "boolean",
            "description": "Local on/off state. Will return true if Local is on."
        }
    }]"#;
    let external_sync = r#"[{
        "resource": "ExternalSync",
        "canGet": true,
        "canSet": "full",
        "canSubscribe": false,
        "requireResId": false,
        "schema": {
            "title": "External Timing Sync",
            "type": "boolean",
            "description": "Get or set whether the Device's clock will synchronize to external MIDI sync related System Real Time Messages"
        }
    }]"#;
    for (resource, example) in [
        (StandardResource::LocalOn, local_on),
        (StandardResource::ExternalSync, external_sync),
    ] {
        let entry = full_default_entry(resource, example);
        assert_eq!(entry.can_set(), CanSet::Full);
        let schema = entry.schema().unwrap().as_object().unwrap().clone();
        assert_eq!(
            schema.get("type").and_then(header::Json::as_str),
            Some("boolean")
        );
    }
}

// M2-107 §2.4, the full example with default settings of ProgramList: paginated, one
// Program Collection to each `resId`, and the columns of its Table.
#[test]
fn the_full_program_list_entry_paginates_and_requires_a_res_id() {
    let example = r#"[{
        "resource": "ProgramList",
        "canGet": true,
        "canSet": "none",
        "canSubscribe": false,
        "canPaginate": true,
        "requireResId": true,
        "schema": {
            "type": "array",
            "title": "Program List",
            "$ref": "http://schema.midi.org/property-exchange/M2-107-S_v1-0_ProgramList.json"
        },
        "columns": [
            {"property": "title", "title": "Program Name"},
            {"property": "category", "title": "Categories"},
            {"property": "tags", "title": "Tags"}
        ]
    }]"#;
    let entry = full_default_entry(StandardResource::ProgramList, example);
    assert!(entry.can_paginate());
    assert!(entry.require_res_id());
    let columns: Vec<_> = entry.columns().iter().map(|c| c.title.as_deref()).collect();
    assert_eq!(
        columns,
        [Some("Program Name"), Some("Categories"), Some("Tags")]
    );
}
