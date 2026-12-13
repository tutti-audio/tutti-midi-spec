//! Tests of the kind.

use crate::testing::*;
use crate::*;

// M2-103 §14: Property Data of a Resource this crate has no type for is kept as
// JSON, whether the manufacturer's or not modelled; a typed Resource is never opaque.
/// Spec: m2-103/8.1#1
#[test]
fn a_resource_without_a_type_is_opaque_json() {
    let program = custom("X-ProgramEdit");
    let data = ok(program.clone(), r#"{"name":"PIANO 4","lfoSpeed":30}"#);
    assert_eq!(data.resource(), program);
    let PeData::Opaque(opaque) = &data else {
        panic!("not opaque");
    };
    assert!(opaque.body().json().unwrap().as_object().is_some());
    let state = PeResource::from_name(&tutti_midi_ci::ResourceName::new("TuningList").unwrap());
    assert!(matches!(
        state,
        PeResource::Untyped(UntypedResource::Unmodelled(_))
    ));
    assert!(matches!(ok(state, "[]"), PeData::Opaque(_)));
}

// M2-103 §14.3: a standard Resource's name is the standard Resource, so no entry
// that may override flags is made for it, and a manufacturer's name is custom.
/// Spec: m2-103/14.3#3
#[test]
fn a_standard_or_manufacturer_name_is_not_unmodelled() {
    for name in ["DeviceInfo", "JSONSchema", "State", "X-Anything"] {
        assert_eq!(UnmodelledResource::new(name), None, "{name}");
    }
    assert!(UnmodelledResource::new("TuningList").is_some());
    let name = tutti_midi_ci::ResourceName::new("DeviceInfo").unwrap();
    assert_eq!(
        PeResource::from_name(&name),
        PeResource::Standard(StandardResource::DeviceInfo)
    );
}

// M2-103 §8.4: a manufacturer Resource is named `X-` and 1 to 33 alphanumerics;
// §8.6: a List Resource's name ends `List`.
/// Spec: m2-103/8.4#3, m2-103/8.6#1
#[test]
fn resource_names_follow_8_4_and_8_6() {
    assert!(CustomResource::new("X-Anything").is_some());
    assert!(CustomResource::new("X-").is_none());
    assert!(CustomResource::new("Anything").is_none());
    assert!(CustomResource::new(&format!("X-{}", "a".repeat(35))).is_none());
    assert!(custom("X-SongList").is_list());
    assert!(!custom("X-Song").is_list());
    for (resource, list) in [
        (StandardResource::ProgramList, true),
        (StandardResource::ResourceList, true),
        (StandardResource::LocalOn, false),
        (StandardResource::DeviceInfo, false),
        (StandardResource::JsonSchema, false),
    ] {
        assert_eq!(resource.is_list(), list, "{}", resource.as_str());
    }
}

// M2-103 §8: the Resources of the specifications have their spec's names, each
// Pascal Case, and a name with a space is no Resource name.
/// Spec: m2-103/8#2
#[test]
fn the_wire_names_of_the_resources_are_the_specs_and_pascal_case() {
    for (resource, name) in [
        (StandardResource::ResourceList, "ResourceList"),
        (StandardResource::DeviceInfo, "DeviceInfo"),
        (StandardResource::ChannelList, "ChannelList"),
        (StandardResource::JsonSchema, "JSONSchema"),
        (StandardResource::ModeList, "ModeList"),
        (StandardResource::CurrentMode, "CurrentMode"),
        (StandardResource::ChannelMode, "ChannelMode"),
        (StandardResource::BasicChannelRx, "BasicChannelRx"),
        (StandardResource::BasicChannelTx, "BasicChannelTx"),
        (StandardResource::ProgramList, "ProgramList"),
        (StandardResource::LocalOn, "LocalOn"),
        (StandardResource::ExternalSync, "ExternalSync"),
        (StandardResource::AllCtrlList, "AllCtrlList"),
        (StandardResource::ChCtrlList, "ChCtrlList"),
        (StandardResource::CtrlMapList, "CtrlMapList"),
        (StandardResource::StateList, "StateList"),
        (StandardResource::State, "State"),
    ] {
        assert_eq!(resource.as_str(), name);
        assert_eq!(PeResource::from_name(&resource.name()), resource);
        assert!(name.starts_with(|c: char| c.is_ascii_uppercase()), "{name}");
        assert!(name.chars().all(|c| c.is_ascii_alphanumeric()), "{name}");
    }
    for spaced in [
        "Program List",
        "ProgramList ",
        " ProgramList",
        "X-Program Edit",
    ] {
        assert!(
            tutti_midi_ci::ResourceName::new(spaced).is_none(),
            "{spaced:?}"
        );
    }
    assert!(CustomResource::new("X-Program Edit").is_none());
}

#[test]
fn every_standard_name_is_a_valid_resource_name() {
    for standard in StandardResource::ALL {
        let resource = PeResource::from(standard);
        assert_eq!(resource.name().as_str(), standard.as_str());
        assert_eq!(PeResource::from_name(&resource.name()), resource);
    }
}

#[test]
fn each_row_sits_at_its_resources_discriminant() {
    for (i, row) in super::ROWS.iter().enumerate() {
        assert_eq!(row.resource as usize, i, "{}", row.name);
    }
}
