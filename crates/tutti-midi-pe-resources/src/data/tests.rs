//! Tests of the data.

use crate::testing::*;
use crate::*;
use tutti_midi_ci::MediaType;
use tutti_midi_ci::PeJson;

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

// M2-103 §8.3: a media type is declared by type and subtype; the parameters and the
// case of a request's media type do not make it another type.
/// Spec: m2-103/8.1#2
#[test]
fn a_media_type_is_matched_by_type_and_subtype() {
    let entry = custom_entry("X-Blob", r#"{"title":"Blob"}"#)
        .can_set(CanSet::Full)
        .media_types(vec![MediaType::OCTET_STREAM])
        .build()
        .unwrap();
    let set_of = |text: &str| {
        let binary = PeBinary::new(MediaType::new(text).unwrap(), vec![1]).unwrap();
        let data = PeData::Opaque(PeOpaque::binary(custom_name("X-Blob"), binary));
        ResourceSet::full(crate::testing::target(custom("X-Blob")), data).unwrap()
    };
    assert_eq!(
        set_of("Application/Octet-Stream; x=1").check(&entry),
        Ok(())
    );
    assert!(matches!(
        set_of("application/x-other; application/octet-stream").check(&entry),
        Err(RequestRefusedError::MediaTypeNotDeclared { .. })
    ));
    // What is written is the type as it was made.
    let (written, _) = blob_data("X-Blob", &[1]).to_wire();
    assert_eq!(written, Some(octets()));
    assert_eq!(PeData::LocalOn(true).to_wire().0, None);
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

// An extension is the manufacturer's when its name starts `x-` (M2-103 §6.1.4).
/// Spec: m2-103/6.1.4#2
#[test]
fn only_a_vendor_name_is_an_extension() {
    let mut extensions = PeExtensions::default();
    let plain = tutti_midi_ci::PropertyName::new("title").unwrap();
    assert!(extensions.insert(plain, PeJson::Null).is_err());
    let vendor = tutti_midi_ci::PropertyName::new("x-key").unwrap();
    assert!(extensions.insert(vendor, PeJson::Bool(true)).is_ok());
}
