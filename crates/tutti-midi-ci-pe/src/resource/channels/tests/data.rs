//! Tests of the resource channels.

use crate::encoding::Mutual;
use crate::property::InvalidValueError;
use crate::property::ManufacturerSpecific;
use crate::property::ManufacturerSpecificError;
use crate::resource::Defined;
use crate::resource::links::ColumnSource;
use crate::resource::resource_list;
use crate::resource::resource_list::CanSet;
use crate::resource::resource_list::EntryError;
use crate::testing::*;
use crate::*;

// M2-117 §3.4.1 Table 17: a link has a `role`, `cluster` among them, of at most 32
// characters (M2-103 Table 64).
#[test]
fn a_link_role_is_at_most_32_characters() {
    let link = |role: &str| {
        format!(
            r#"[{{"title":"T","channel":1,"links":[{{"resource":"ChCtrlList","resId":"m","role":"{role}"}}]}}]"#
        )
    };
    assert!(decode(Defined::ChannelList, &link("cluster")).is_ok());
    assert!(decode(Defined::ChannelList, &link(&"r".repeat(32))).is_ok());
    assert!(decode(Defined::ChannelList, &link(&"r".repeat(33))).is_err());
}

// M2-103 §14.3 Table 84, M2-107 §2.4, M2-106 §3.4: an entry is written without the
// properties that have their defaults, and a default is the Resource's own.
/// Spec: m2-103/14.3#2
#[test]
fn a_default_entry_is_minimal() {
    let minimal = |resource: Defined| {
        resource_list::Entry::standard(resource)
            .build()
            .unwrap()
            .to_json()
            .encode()
    };
    assert_eq!(
        minimal(Defined::ChannelList),
        br#"{"resource":"ChannelList"}"#
    );
    // ProgramList paginates and needs a resId by default; CurrentMode can be set.
    assert_eq!(
        minimal(Defined::ProgramList),
        br#"{"resource":"ProgramList"}"#
    );
    assert_eq!(
        minimal(Defined::CurrentMode),
        br#"{"resource":"CurrentMode"}"#
    );
    let programs = resource_list::Entry::standard(Defined::ProgramList)
        .build()
        .unwrap();
    assert!(programs.can_paginate() && programs.require_res_id());
    let mode = resource_list::Entry::standard(Defined::CurrentMode)
        .build()
        .unwrap();
    assert_eq!(mode.can_set(), CanSet::Full);
    let subscribable = resource_list::Entry::standard(Defined::ChannelList)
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
    let entry = resource_list::Entry::standard;
    let received = |text: &str| resource_list::Entry::from_json(&json(text));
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
                Err(property::Error {
                    fault: property::ValueError::NotValid(InvalidValueError::Entry(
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
    for resource in Defined::ALL {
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
                resource_list::Entry::from_json(&json(&format!(
                    r#"{{"resource":"{}",{flag}}}"#,
                    resource.as_str()
                )))
            };
            let refused = entry(&flipped);
            let Err(property::Error {
                fault:
                    property::ValueError::NotValid(InvalidValueError::Entry(
                        EntryError::NotOverridable {
                            property: named, ..
                        },
                    )),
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
    assert!(entry(Defined::ChannelList).fc_on_get(true).build().is_ok());
    assert!(
        entry(Defined::ChannelList)
            .encodings(vec![Mutual::Ascii, Mutual::ZlibMcoded7])
            .build()
            .is_ok()
    );
    // In a ResourceList the same rule holds.
    assert!(
        decode(
            Defined::ResourceList,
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
    let property::Data::ResourceList(list) = round_trips(Defined::ResourceList, text) else {
        panic!("not ResourceList");
    };
    let columns = list.as_slice()[0].columns();
    assert_eq!(columns.len(), 3);
    assert_eq!(
        columns[2].source,
        ColumnSource::Link(Defined::ProgramList.into())
    );
    for bad in [
        r#"{"title":"x"}"#,
        r#"{"property":"a","link":"B"}"#,
        r#"{"property":"not a name"}"#,
    ] {
        let text = format!(r#"[{{"resource":"ChannelList","columns":[{bad}]}}]"#);
        assert!(decode(Defined::ResourceList, &text).is_err(), "{text}");
    }
}

// M2-103 §8.6.1: a list object holds plain values and arrays of plain values or
// strings, never a nested object; an `x-` property is no exception, read or inserted.
/// Spec: m2-103/8.6.1#3
#[test]
fn a_list_object_extension_holds_no_nested_object() {
    let entry = |extra: &str| format!(r#"[{{"title":"T","channel":1,{extra}}}]"#);
    let decode = |extra: &str| property::Data::decode(Defined::ChannelList, &json(&entry(extra)));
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
                Err(property::Error {
                    fault: property::ValueError::NotValid(InvalidValueError::Extension(
                        ManufacturerSpecificError::Nested
                    )),
                    ..
                })
            ),
            "{nested}"
        );
    }
    let name = crate::header::PropertyName::new("x-obj").unwrap();
    let mut manufacturer_specific = ManufacturerSpecific::default();
    assert_eq!(
        manufacturer_specific.insert(name.clone(), json(r#"{"a":1}"#)),
        Err(ManufacturerSpecificError::Nested)
    );
    assert_eq!(
        manufacturer_specific.insert(name, json(r#"[{"a":1}]"#)),
        Err(ManufacturerSpecificError::Nested)
    );
    assert!(manufacturer_specific.is_empty());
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
        |resource: &str| property::Data::decode(Defined::ChannelList, &json(&entry(resource)));
    assert!(decode("X-OptionList").is_ok());
    assert!(matches!(
        decode("X-Options"),
        Err(property::Error {
            fault: property::ValueError::NotValid(InvalidValueError::NotAListResource),
            ..
        })
    ));
}

// M2-103 §6.1: a number in Property Data is decimal too: the writer writes the
// numbers of a Resource as decimal digits and a hexadecimal literal is not JSON.
