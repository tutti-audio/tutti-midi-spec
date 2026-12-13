//! Tests of the resource resource_list.

use crate::testing::*;
use crate::*;
use tutti_midi_ci::MediaType;
use tutti_midi_ci::PeEncoding;
use tutti_midi_ci::PeTextError;
use tutti_midi_ci::UnlistedTextError;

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
        PeDataValueError::NotValid(InvalidValueError::Text(PeTextError::Character { .. }))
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
        PeDataValueError::NotValid(InvalidValueError::Text(PeTextError::Character { .. }))
    ));
    let error = fails(
        StandardResource::ResourceList,
        &entry(r#""encodings":["ASCII","gzip"]"#),
    );
    assert!(matches!(
        error.fault,
        PeDataValueError::NotValid(InvalidValueError::Unlisted(UnlistedTextError { allowed }))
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
            .encodings(vec![PeEncoding::Mcoded7])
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
