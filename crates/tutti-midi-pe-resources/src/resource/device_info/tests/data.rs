//! Tests of the resource device_info.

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

// M2-105 §3.2 Table 6: DeviceInfo, with ids that are the bytes of Discovery.
#[test]
fn device_info_reads_the_ids_of_table_6() {
    let text = r#"{"version":"1.0","manufacturerId":[125,0,0],"manufacturer":"Educational Use",
        "familyId":[0,0],"family":"Test Range","modelId":[48,0],"model":"MIDI-CI Test Workbench",
        "versionId":[0,0,1,0],"links":[{"resource":"X-SystemSettings"},{"resource":"X-LocalOn"}]}"#;
    let PeData::DeviceInfo(info) = ok(StandardResource::DeviceInfo, text) else {
        panic!("not DeviceInfo");
    };
    assert_eq!(info.identity.manufacturer, ManufacturerId::NON_COMMERCIAL);
    assert_eq!(info.identity.family.map(U7::get), [0, 0]);
    assert_eq!(info.identity.model.map(U7::get), [48, 0]);
    assert_eq!(info.identity.revision.get().map(U7::get), [0, 0, 1, 0]);
    assert_eq!(info.manufacturer.as_str(), "Educational Use");
    assert_eq!(info.version.as_str(), "1.0");
    assert_eq!(info.links.len(), 2);
    assert_eq!(info.links[0].resource, custom("X-SystemSettings"));
}

// M2-105 Table 5: the data is written back as the ids and names it holds.
/// Spec: m2-105/3.2#2
#[test]
fn device_info_is_written_with_its_ids_in_bytes() {
    let text = r#"{"manufacturerId":[125,0,0],"manufacturer":"Educational Use","familyId":[0,0],
        "family":"Example Range","modelId":[48,0],"model":"Example Pedal","versionId":[0,0,1,0],
        "version":"1.0","serialNumber":"A1"}"#;
    round_trips(StandardResource::DeviceInfo, text);
}

// M2-105 Table 5 marks the ids and the four names required, and M2-103 §8.3 has a
// required string not empty.
/// Spec: m2-103/8.3#4
#[test]
fn device_info_requires_its_properties() {
    let full = r#"{"manufacturerId":[125,0,0],"manufacturer":"M","familyId":[0,0],"family":"F",
        "modelId":[0,0],"model":"X","versionId":[0,0,0,0],"version":"1"}"#;
    assert!(decode(StandardResource::DeviceInfo, full).is_ok());
    for key in [
        "manufacturerId",
        "manufacturer",
        "familyId",
        "family",
        "modelId",
        "model",
        "versionId",
        "version",
    ] {
        let mut object = json(full);
        if let PeJson::Object(o) = &mut object {
            o.remove(key);
        }
        let error = PeData::decode(StandardResource::DeviceInfo, &object).unwrap_err();
        assert_eq!(error.fault, PeDataValueError::Missing, "{key}");
    }
    // A required string is never empty.
    for (key, value) in [
        ("manufacturer", "M"),
        ("family", "F"),
        ("model", "X"),
        ("version", "1"),
    ] {
        let empty = full.replace(&format!(r#""{key}":"{value}""#), &format!(r#""{key}":"""#));
        assert_ne!(empty, full, "{key}");
        assert_eq!(
            fails(StandardResource::DeviceInfo, &empty).fault,
            PeDataValueError::Missing,
            "{key}"
        );
    }
    assert_eq!(
        fails(
            StandardResource::ChannelList,
            r#"[{"title":"","channel":1}]"#
        )
        .fault,
        PeDataValueError::Missing
    );
}

// M2-105 Table 5: the ids are arrays of data bytes, which are 7-bit, of the length
// Discovery gives them.
#[test]
fn device_info_ids_are_7_bit_arrays_of_the_right_length() {
    let with = |field: &str| {
        format!(
            r#"{{"manufacturerId":[125,0,0],"manufacturer":"M","familyId":[0,0],"family":"F",
            "modelId":[0,0],"model":"X","versionId":[0,0,0,0],"version":"1"{field}}}"#
        )
    };
    assert!(decode(StandardResource::DeviceInfo, &with("")).is_ok());
    for bad in [
        with("").replace("[125,0,0]", "[128,0,0]"),
        with("").replace("[125,0,0]", "[125,0]"),
        with("").replace(r#""familyId":[0,0]"#, r#""familyId":[0,0,0]"#),
        with("").replace("[0,0,0,0]", "[0,0,0,-1]"),
    ] {
        assert!(decode(StandardResource::DeviceInfo, &bad).is_err(), "{bad}");
    }
}

// M2-103 §6.1.4: a property named `x-` is the manufacturer's, kept inside an AMEI
// Resource; an unknown property that is not one is a later version's.
/// Spec: m2-103/6.1.4#2, m2-103/6.1.4#3
#[test]
fn a_manufacturer_property_is_kept_and_written_back() {
    let text = r#"{"manufacturerId":[125,0,0],"manufacturer":"Educational Use","familyId":[0,0],
        "family":"Example Range","modelId":[48,0],"model":"Example Pedal",
        "versionId":[0,0,1,0],"version":"1.0","x-uniqueKey":"myuniquevalue"}"#;
    let PeData::DeviceInfo(info) = round_trips(StandardResource::DeviceInfo, text) else {
        panic!("not DeviceInfo");
    };
    assert_eq!(
        info.extensions.get("x-uniqueKey"),
        Some(&PeJson::String("myuniquevalue".to_owned()))
    );
    let later = text.replace(r#""x-uniqueKey":"myuniquevalue""#, r#""futureProp":1"#);
    assert!(decode(StandardResource::DeviceInfo, &later).is_ok());
    // M2-103 §6.1: a name is alphanumeric and not only digits.
    let bad = text.replace(r#""x-uniqueKey""#, r#""not_a_name""#);
    assert!(matches!(
        fails(StandardResource::DeviceInfo, &bad).fault,
        PeDataValueError::NotValid(InvalidValueError::PropertyName(PropertyNameError::Text(
            PeTextError::Character { .. }
        )))
    ));
}

// M2-105 §5.1 Table 24: JSONSchema is a JSON Schema, an object.
#[test]
fn json_schema_is_an_object() {
    let text = r#"{"$schema":"http://json-schema.org/draft-04/schema#","type":"object",
        "properties":{"audioOut":{"type":"string","enum":["USB","line"]}}}"#;
    let PeData::JsonSchema(schema) = round_trips(StandardResource::JsonSchema, text) else {
        panic!("not JSONSchema");
    };
    assert!(schema.as_object().get("properties").is_some());
    assert!(decode(StandardResource::JsonSchema, "[]").is_err());
}

// M2-103 §14.1 Table 82: ResourceList entries, the `encodings` of one spelled
// MCoded7, and defaults filled in where an entry names nothing (§14.3).
#[test]
fn resource_list_reads_table_82() {
    let text = r#"[{"resource":"DeviceInfo"},{"resource":"ChannelList","canSubscribe":true},
        {"resource":"ProgramList"},
        {"resource":"X-Buffer","canSet":"full","mediaTypes":["application/octet-stream"],
         "encodings":["MCoded7"],"schema":{"title":"Buffer"}}]"#;
    let PeData::ResourceList(list) = ok(StandardResource::ResourceList, text) else {
        panic!("not ResourceList");
    };
    let device = list.entry(&StandardResource::DeviceInfo).unwrap();
    assert!(device.can_get());
    assert_eq!(device.can_set(), CanSet::None);
    assert!(!device.can_subscribe());
    assert_eq!(device.encodings(), [PeEncoding::Ascii]);
    assert!(
        list.entry(&StandardResource::ChannelList)
            .unwrap()
            .can_subscribe()
    );
    let buffer = list.entry(&custom("X-Buffer")).unwrap();
    assert_eq!(buffer.can_set(), CanSet::Full);
    assert_eq!(buffer.encodings(), [PeEncoding::Mcoded7]);
    assert_eq!(
        buffer.media_types(),
        [MediaType::new("application/octet-stream").unwrap()]
    );
}

// M2-103 §14: ResourceList has no entry for itself, and each Resource has one entry.
/// Spec: m2-103/9.1#3, m2-103/14#4
#[test]
fn resource_list_does_not_list_itself_or_repeat() {
    assert_eq!(
        ResourceEntry::standard(StandardResource::ResourceList).build(),
        Err(EntryError::ListsItself)
    );
    assert!(
        decode(
            StandardResource::ResourceList,
            r#"[{"resource":"ResourceList"}]"#
        )
        .is_err()
    );
    let twice = r#"[{"resource":"DeviceInfo"},{"resource":"DeviceInfo"}]"#;
    assert!(decode(StandardResource::ResourceList, twice).is_err());
}

/// Spec: m2-104/7.1.3#1
#[test]
fn a_device_info_fault_carries_the_manufacturer_bytes_error() {
    let text = |id: &str| {
        format!(
            r#"{{"manufacturerId":{id},"manufacturer":"M","familyId":[0,0],"family":"F","modelId":[0,0],"model":"X","versionId":[0,0,0,0],"version":"1"}}"#
        )
    };
    assert_eq!(
        fails(StandardResource::DeviceInfo, &text("[0,0,0]")).fault,
        PeDataValueError::NotValid(InvalidValueError::ManufacturerId(
            ManufacturerBytesError::AllZero
        ))
    );
    assert_eq!(
        fails(StandardResource::DeviceInfo, &text("[65,1,0]")).fault,
        PeDataValueError::NotValid(InvalidValueError::ManufacturerId(
            ManufacturerBytesError::TrailingBytes { first: 65 }
        ))
    );
}
