//! Tests of the resource device_info.

mod data;

use crate::header;
use crate::header::PropertyNameError;
use crate::testing::*;
use crate::*;
use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::sysex::ManufacturerIdError;

// M2-105 §3.2 Table 6: DeviceInfo, with ids that are the bytes of Discovery.
#[test]
fn device_info_reads_the_ids_of_table_6() {
    let text = r#"{"version":"1.0","manufacturerId":[125,0,0],"manufacturer":"Educational Use",
        "familyId":[0,0],"family":"Test Range","modelId":[48,0],"model":"MIDI-CI Test Workbench",
        "versionId":[0,0,1,0],"links":[{"resource":"X-SystemSettings"},{"resource":"X-LocalOn"}]}"#;
    let crate::data::Property::DeviceInfo(info) = ok(StandardResource::DeviceInfo, text) else {
        panic!("not DeviceInfo");
    };
    assert_eq!(info.identity.manufacturer, ManufacturerId::NON_COMMERCIAL);
    assert_eq!(info.identity.family_code.map(U7::get), [0, 0]);
    assert_eq!(info.identity.family_member_code.map(U7::get), [48, 0]);
    assert_eq!(
        info.identity.software_revision_level.get().map(U7::get),
        [0, 0, 1, 0]
    );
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
        if let header::Json::Object(o) = &mut object {
            o.remove(key);
        }
        let error =
            crate::data::Property::decode(StandardResource::DeviceInfo, &object).unwrap_err();
        assert_eq!(error.fault, fields::ValueError::Missing, "{key}");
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
            fields::ValueError::Missing,
            "{key}"
        );
    }
    assert_eq!(
        fails(
            StandardResource::ChannelList,
            r#"[{"title":"","channel":1}]"#
        )
        .fault,
        fields::ValueError::Missing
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
    let crate::data::Property::DeviceInfo(info) = round_trips(StandardResource::DeviceInfo, text)
    else {
        panic!("not DeviceInfo");
    };
    assert_eq!(
        info.manufacturer_specific.get("x-uniqueKey"),
        Some(&header::Json::String("myuniquevalue".to_owned()))
    );
    let later = text.replace(r#""x-uniqueKey":"myuniquevalue""#, r#""futureProp":1"#);
    assert!(decode(StandardResource::DeviceInfo, &later).is_ok());
    // M2-103 §6.1: a name is alphanumeric and not only digits.
    let bad = text.replace(r#""x-uniqueKey""#, r#""not_a_name""#);
    assert!(matches!(
        fails(StandardResource::DeviceInfo, &bad).fault,
        fields::ValueError::NotValid(InvalidValueError::PropertyName(PropertyNameError::Text(
            header::TextError::Character { .. }
        )))
    ));
}

// M2-105 §5.1 Table 24: JSONSchema is a JSON Schema, an object.
#[test]
fn json_schema_is_an_object() {
    let text = r#"{"$schema":"http://json-schema.org/draft-04/schema#","type":"object",
        "properties":{"audioOut":{"type":"string","enum":["USB","line"]}}}"#;
    let crate::data::Property::JsonSchema(schema) = round_trips(StandardResource::JsonSchema, text)
    else {
        panic!("not JSONSchema");
    };
    assert!(schema.as_object().get("properties").is_some());
    assert!(decode(StandardResource::JsonSchema, "[]").is_err());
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
        fields::ValueError::NotValid(InvalidValueError::ManufacturerId(
            ManufacturerIdError::AllZero
        ))
    );
    assert_eq!(
        fails(StandardResource::DeviceInfo, &text("[65,1,0]")).fault,
        fields::ValueError::NotValid(InvalidValueError::ManufacturerId(
            ManufacturerIdError::TrailingBytes { first: 65 }
        ))
    );
}
