//! Tests of the kind.

use crate::kind::Resource;
use crate::testing::*;
use crate::*;

// M2-103 §14.3: a standard Resource's name is the standard Resource, so no entry
// that may override flags is made for it, and a manufacturer's name is custom.
/// Spec: m2-103/14.3#3
#[test]
fn a_standard_or_manufacturer_name_is_not_unknown() {
    for name in ["DeviceInfo", "JSONSchema", "State", "X-Anything"] {
        assert_eq!(UnknownResource::new(name), None, "{name}");
    }
    assert!(UnknownResource::new("TuningList").is_some());
    let name = crate::header::ResourceName::new("DeviceInfo").unwrap();
    assert_eq!(
        Resource::from_name(&name),
        Resource::Standard(StandardResource::DeviceInfo)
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
        assert_eq!(Resource::from_name(&resource.to_resource_name()), resource);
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
            crate::header::ResourceName::new(spaced).is_none(),
            "{spaced:?}"
        );
    }
    assert!(CustomResource::new("X-Program Edit").is_none());
}

#[test]
fn every_standard_name_is_a_valid_resource_name() {
    for standard in StandardResource::ALL {
        let resource = Resource::from(standard);
        assert_eq!(resource.to_resource_name().as_str(), standard.as_str());
        assert_eq!(Resource::from_name(&resource.to_resource_name()), resource);
    }
}

/// The resources that need a `resId`, that Set can write, and that paginate are the ones the
/// specifications name: M2-103 §8.5 (`JSONSchema`, `ProgramList`), M2-117 (`ChCtrlList`,
/// `CtrlMapList`), M2-111 (`State`) need one; M2-106 to M2-112 make the settings Set-able.
#[test]
fn each_standard_resource_has_the_defaults_its_specification_gives() {
    use StandardResource as R;
    let needs_res_id = [
        R::JsonSchema,
        R::ProgramList,
        R::ChCtrlList,
        R::CtrlMapList,
        R::State,
    ];
    let settable = [
        R::CurrentMode,
        R::BasicChannelRx,
        R::BasicChannelTx,
        R::LocalOn,
        R::ExternalSync,
        R::State,
    ];
    for resource in R::ALL {
        let defaults = resource.defaults();
        assert_eq!(
            (
                defaults.require_res_id,
                defaults.can_set == CanSet::Full,
                defaults.can_paginate
            ),
            (
                needs_res_id.contains(&resource),
                settable.contains(&resource),
                resource == R::ProgramList
            ),
            "{resource}"
        );
        assert!(defaults.can_get && !defaults.can_subscribe, "{resource}");
    }
}
