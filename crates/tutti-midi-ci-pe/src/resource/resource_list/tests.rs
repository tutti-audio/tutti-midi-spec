//! Tests of the resource resource_list.

use crate::encoding::Mutual;
use crate::header;
use crate::header::MediaType;
use crate::header::UnlistedTextError;
use crate::resource::links;
use crate::testing::*;
use crate::*;

// M2-103 §14.4, Table 86: a manufacturer JSON Resource gives a schema with at least
// a title and a type.
/// Spec: m2-103/14.4#2, m2-103/14.4#3, m2-103/14.6#3
#[test]
fn a_custom_entry_needs_a_schema_with_a_title() {
    let wifi = || custom_name("X-WIFIOn");
    for incomplete in [
        r#"{"type":"boolean"}"#,
        r#"{"title":"WIFI Enabled"}"#,
        r#"{"title":"WIFI Enabled","type":7}"#,
        r#"{"title":3,"type":"boolean"}"#,
    ] {
        assert!(
            matches!(
                ResourceEntry::custom(wifi(), json(incomplete)).build(),
                Err(EntryError::SchemaIncomplete(_))
            ),
            "{incomplete}"
        );
    }
    let schema =
        json(r#"{"title":"WIFI Enabled","description":"Turn WIFI on or Off","type":"boolean"}"#);
    let entry = ResourceEntry::custom(wifi(), schema.clone())
        .can_set(CanSet::Full)
        .build()
        .unwrap();
    let text = entry.to_json();
    assert_eq!(
        text,
        json(
            r#"{"resource":"X-WIFIOn","canSet":"full","schema":{"title":"WIFI Enabled","description":"Turn WIFI on or Off","type":"boolean"}}"#
        )
    );
    assert_eq!(ResourceEntry::from_json(&text), Ok(entry));
}

// A fault of a value names the type's own error, not only that the value failed.
/// Spec: m2-103/8.4#1
#[test]
fn a_resource_name_fault_carries_the_text_error() {
    let error = fails(
        StandardResource::ResourceList,
        r#"[{"resource":"has space","canGet":true}]"#,
    );
    assert_eq!(error.place.to_string(), "resource entry.resource");
    assert!(matches!(
        error.fault,
        fields::ValueError::NotValid(InvalidValueError::Text(header::TextError::Character { .. }))
    ));
}

/// Spec: m2-103/14.2#1
#[test]
fn a_list_entry_fault_carries_the_error_of_the_entry_type() {
    let entry = |extra: &str| format!(r#"[{{"resource":"X-Buffer",{extra}}}]"#);
    let error = fails(
        StandardResource::ResourceList,
        &entry(r#""mediaTypes":["text/plain","bell\u0007"]"#),
    );
    assert_eq!(error.place.to_string(), "resource entry.mediaTypes");
    assert!(matches!(
        error.fault,
        fields::ValueError::NotValid(InvalidValueError::Text(header::TextError::Character { .. }))
    ));
    let error = fails(
        StandardResource::ResourceList,
        &entry(r#""encodings":["ASCII","gzip"]"#),
    );
    assert!(matches!(
        error.fault,
        fields::ValueError::NotValid(InvalidValueError::Unlisted(UnlistedTextError { allowed }))
            if allowed.contains(&"Mcoded7")
    ));
}

// M2-103 §14.6: a Resource that is not JSON leaves the schema `type` empty, and its
// `mediaTypes` says what the data is; the schema still has its `title`.
/// Spec: m2-103/14.6#1
#[test]
fn a_non_json_entry_leaves_the_schema_type_empty() {
    let sample = |schema: &str| {
        ResourceEntry::custom(custom_name("X-Sample"), json(schema))
            .can_set(CanSet::Full)
            .media_types(vec![MediaType::new("audio/wav").unwrap()])
            .encodings(vec![Mutual::Mcoded7])
            .build()
    };
    assert!(sample(r#"{"title":"Sample Upload","description":"Upload the sample here"}"#).is_ok());
    assert!(sample(r#"{"title":"Sample Upload","type":[]}"#).is_ok());
    assert!(matches!(
        sample(r#"{"title":"Sample Upload","type":"string"}"#),
        Err(EntryError::SchemaTypedNonJson(_))
    ));
    assert!(matches!(
        sample(r#"{"type":[]}"#),
        Err(EntryError::SchemaIncomplete(_))
    ));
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
                Err(fields::DataError {
                    fault: fields::ValueError::NotValid(InvalidValueError::Entry(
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
            let Err(fields::DataError {
                fault:
                    fields::ValueError::NotValid(InvalidValueError::Entry(EntryError::NotOverridable {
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
            .encodings(vec![Mutual::Ascii, Mutual::ZlibMcoded7])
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
    let data::Property::ResourceList(list) = round_trips(StandardResource::ResourceList, text)
    else {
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

// M2-103 §14.4, §14: an entry a peer sent is read as it is, where a device building one
// is refused.
#[test]
fn a_received_entry_is_taken_where_a_built_one_is_refused() {
    let from_json = |text: &str| ResourceEntry::from_json(&json(text));
    assert!(from_json(r#"{"resource":"X-NoSchema"}"#).is_ok());
    // A schema is the sender's to complete, and a standard Resource's entry in
    // M2-107's example carries one.
    assert!(from_json(r#"{"resource":"X-A","schema":{"title":"A"}}"#).is_ok());
    assert!(
        from_json(r#"{"resource":"ProgramList","schema":{"type":"array","title":"Program List"}}"#)
            .is_ok()
    );
    assert!(matches!(
        custom_entry("X-A", r#"{"title":"A"}"#).build(),
        Err(EntryError::SchemaIncomplete(_))
    ));
    assert!(from_json(r#"{"resource":"ResourceList"}"#).is_ok());
    assert_eq!(
        ResourceEntry::standard(StandardResource::ResourceList).build(),
        Err(EntryError::ListsItself)
    );
    // The list that holds it refuses it.
    assert!(
        decode(
            StandardResource::ResourceList,
            r#"[{"resource":"ResourceList"}]"#
        )
        .is_err()
    );
}

// M2-103 §14.1 Table 82: ResourceList entries, the `encodings` of one spelled
// MCoded7, and defaults filled in where an entry names nothing (§14.3).
#[test]
fn resource_list_reads_table_82() {
    let text = r#"[{"resource":"DeviceInfo"},{"resource":"ChannelList","canSubscribe":true},
        {"resource":"ProgramList"},
        {"resource":"X-Buffer","canSet":"full","mediaTypes":["application/octet-stream"],
         "encodings":["MCoded7"],"schema":{"title":"Buffer"}}]"#;
    let data::Property::ResourceList(list) = ok(StandardResource::ResourceList, text) else {
        panic!("not ResourceList");
    };
    let device = list.entry(&StandardResource::DeviceInfo).unwrap();
    assert!(device.can_get());
    assert_eq!(device.can_set(), CanSet::None);
    assert!(!device.can_subscribe());
    assert_eq!(device.encodings(), [Mutual::Ascii]);
    assert!(
        list.entry(&StandardResource::ChannelList)
            .unwrap()
            .can_subscribe()
    );
    let buffer = list.entry(&custom("X-Buffer")).unwrap();
    assert_eq!(buffer.can_set(), CanSet::Full);
    assert_eq!(buffer.encodings(), [Mutual::Mcoded7]);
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

// M2-103 §14.2.1: `canPaginate` and `columns` are List Resource properties.
/// Spec: m2-103/14.2.1#1
#[test]
fn only_a_list_resource_paginates_and_has_columns() {
    let schema = r#"{"title":"Song","type":"object"}"#;
    let entry = || custom_entry("X-Song", schema);
    assert!(matches!(
        entry().can_paginate(true).build(),
        Err(EntryError::NotAList(_))
    ));
    let columns = vec![links::Column {
        source: ColumnSource::Property(crate::header::PropertyName::new("title").unwrap()),
        title: Some("Title".to_owned()),
    }];
    assert!(matches!(
        entry().columns(columns.clone()).build(),
        Err(EntryError::NotAList(_))
    ));
    let list = || custom_entry("X-SongList", schema);
    assert!(list().can_paginate(true).build().is_ok());
    assert!(list().columns(columns).build().is_ok());
}
