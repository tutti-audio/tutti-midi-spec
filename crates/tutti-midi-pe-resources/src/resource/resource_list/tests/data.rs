//! Tests of the resource resource_list.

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
