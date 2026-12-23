//! Tests of the kind.

use crate::header::ResourceName;
use crate::resource::Custom;
use crate::resource::Defined;
use crate::resource::Resource;
use crate::resource::Unrecognized;
use crate::resource::resource_list::CanSet;
use crate::testing::*;

// M2-103 §14.3: a standard Resource's name is the standard Resource, so no entry
// that may override flags is made for it, and a manufacturer's name is custom.
/// Spec: m2-103/14.3#3
#[test]
fn a_standard_or_manufacturer_name_is_not_unknown() {
    for name in ["DeviceInfo", "JSONSchema", "State", "X-Anything"] {
        assert_eq!(Unrecognized::new(name), None, "{name}");
    }
    assert!(Unrecognized::new("TuningList").is_some());
    let name = ResourceName::new("DeviceInfo").unwrap();
    assert_eq!(
        Resource::from_name(&name),
        Resource::Defined(Defined::DeviceInfo)
    );
}

// M2-103 §8.4: a manufacturer Resource is named `X-` and 1 to 33 alphanumerics;
// §8.6: a List Resource's name ends `List`.
/// Spec: m2-103/8.4#3, m2-103/8.6#1
#[test]
fn resource_names_follow_8_4_and_8_6() {
    assert!(Custom::new("X-Anything").is_some());
    assert!(Custom::new("X-").is_none());
    assert!(Custom::new("Anything").is_none());
    assert!(Custom::new(&format!("X-{}", "a".repeat(35))).is_none());
    assert!(custom("X-SongList").is_list());
    assert!(!custom("X-Song").is_list());
    for (resource, list) in [
        (Defined::ProgramList, true),
        (Defined::ResourceList, true),
        (Defined::LocalOn, false),
        (Defined::DeviceInfo, false),
        (Defined::JsonSchema, false),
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
        (Defined::ResourceList, "ResourceList"),
        (Defined::DeviceInfo, "DeviceInfo"),
        (Defined::ChannelList, "ChannelList"),
        (Defined::JsonSchema, "JSONSchema"),
        (Defined::ModeList, "ModeList"),
        (Defined::CurrentMode, "CurrentMode"),
        (Defined::ChannelMode, "ChannelMode"),
        (Defined::BasicChannelRx, "BasicChannelRx"),
        (Defined::BasicChannelTx, "BasicChannelTx"),
        (Defined::ProgramList, "ProgramList"),
        (Defined::LocalOn, "LocalOn"),
        (Defined::ExternalSync, "ExternalSync"),
        (Defined::AllCtrlList, "AllCtrlList"),
        (Defined::ChCtrlList, "ChCtrlList"),
        (Defined::CtrlMapList, "CtrlMapList"),
        (Defined::StateList, "StateList"),
        (Defined::State, "State"),
    ] {
        assert_eq!(resource.as_str(), name);
        assert_eq!(Resource::from_name(&ResourceName::from(resource)), resource);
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
    assert!(Custom::new("X-Program Edit").is_none());
}

#[test]
fn every_standard_name_is_a_valid_resource_name() {
    for standard in Defined::ALL {
        let resource = Resource::from(standard);
        assert_eq!(ResourceName::from(&resource).as_str(), standard.as_str());
        assert_eq!(
            Resource::from_name(&ResourceName::from(&resource)),
            resource
        );
    }
}

/// The resources that need a `resId`, that Set can write, and that paginate are the ones the
/// specifications name: M2-103 §8.5 (`JSONSchema`, `ProgramList`), M2-117 (`ChCtrlList`,
/// `CtrlMapList`), M2-111 (`State`) need one; M2-106 to M2-112 make the settings Set-able.
#[test]
fn each_standard_resource_has_the_defaults_its_specification_gives() {
    use Defined as R;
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
