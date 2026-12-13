//! Tests of the data.

use crate::testing::*;
use crate::*;
use tutti_midi_ci::MediaType;

// M2-103 §6.1.5: only a Resource without a type holds data that is not JSON; and
// binary data is not of the JSON media type.
#[test]
fn only_an_untyped_resource_holds_binary_data() {
    assert!(PeBinary::new(MediaType::new("application/json").unwrap(), vec![]).is_none());
    // The refusal is of the media type, not of its spelling.
    let shouted = MediaType::new("Application/JSON").unwrap();
    assert!(PeBinary::new(shouted.clone(), vec![]).is_none());
    assert!(PeState::binary(shouted, vec![]).is_none());
    assert!(PeBinary::new(octets(), vec![1, 255]).is_some());
    assert_eq!(
        PeData::decode_bytes(StandardResource::LocalOn, Some(&octets()), b"x"),
        Err(PeDataError::new(
            "LocalOn",
            PeDataValueError::NotValid(InvalidValueError::ResourceIsTyped)
        ))
    );
    let json_bytes = PeData::decode_bytes(StandardResource::LocalOn, None, b"true").unwrap();
    assert_eq!(json_bytes, PeData::LocalOn(true));
}

// M2-103 §6.1.6: Property Data is JSON unless `mediaType` declares another type; a
// parameter of `application/json` does not make the data another type.
/// Spec: m2-103/6.1.6#1
#[test]
fn json_with_parameters_decodes_as_a_typed_value() {
    let media = MediaType::new("application/json; charset=utf-8").unwrap();
    assert_eq!(
        PeData::decode_bytes(StandardResource::LocalOn, Some(&media), b"true"),
        Ok(PeData::LocalOn(true))
    );
}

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
    let OpaqueBody::Json(body) = opaque.body() else {
        panic!("not JSON");
    };
    assert!(body.as_object().is_some());
    let state = PeResource::from_name(&tutti_midi_ci::ResourceName::new("TuningList").unwrap());
    assert!(matches!(
        state,
        PeResource::Untyped(UntypedResource::Unmodelled(_))
    ));
    assert!(matches!(ok(state, "[]"), PeData::Opaque(_)));
}

/// Property Data that is not JSON answers `to_json` with its binary data, whose media type
/// the header declares (M2-103 §6.1.5), and a typed Resource's data is always JSON.
#[test]
fn data_that_is_not_json_is_its_binary_in_place_of_json() {
    let binary = PeBinary::octet_stream(vec![1, 2, 3]);
    let data = PeData::Opaque(PeOpaque::binary(custom_name("X-Blob"), binary.clone()));
    assert_eq!(data.to_json(), Err(&binary));
    assert_eq!(
        data.to_wire(),
        (Some(MediaType::OCTET_STREAM), vec![1, 2, 3])
    );
    assert!(PeData::LocalOn(true).to_json().is_ok());
}
