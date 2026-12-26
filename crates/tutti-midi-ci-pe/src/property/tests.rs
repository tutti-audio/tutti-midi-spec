//! Tests of the data.

use crate::header::MediaType;
use crate::property::Data;
use crate::property::Error;
use crate::property::InvalidValueError;
use crate::property::NonJson;
use crate::property::OtherBody;
use crate::property::OtherData;
use crate::property::PropertyStyleError;
use crate::property::ValueError;
use crate::resource::Defined;
use crate::resource::Other;
use crate::resource::state;
use crate::testing::*;
use crate::*;

// M2-103 §6.1.5: only a Resource without a type holds data that is not JSON; and
// binary data is not of the JSON media type.
#[test]
fn only_an_untyped_resource_holds_binary_data() {
    assert!(NonJson::new(MediaType::new("application/json").unwrap(), vec![]).is_none());
    // The refusal is of the media type, not of its spelling.
    let shouted = MediaType::new("Application/JSON").unwrap();
    assert!(NonJson::new(shouted.clone(), vec![]).is_none());
    assert!(state::Body::binary(shouted, vec![]).is_none());
    assert!(NonJson::new(octets(), vec![1, 255]).is_some());
    assert_eq!(
        Data::decode_bytes(Defined::LocalOn, Some(&octets()), b"x"),
        Err(Error::new(
            "LocalOn",
            ValueError::NotValid(InvalidValueError::ResourceIsTyped)
        ))
    );
    let json_bytes = Data::decode_bytes(Defined::LocalOn, None, b"true").unwrap();
    assert_eq!(json_bytes, Data::LocalOn(true));
}

// M2-103 §6.1.6: Property Data is JSON unless `mediaType` declares another type; a
// parameter of `application/json` does not make the data another type.
/// Spec: m2-103/6.1.6#1
#[test]
fn json_with_parameters_decodes_as_a_typed_value() {
    let media = MediaType::new("application/json; charset=utf-8").unwrap();
    assert_eq!(
        Data::decode_bytes(Defined::LocalOn, Some(&media), b"true"),
        Ok(Data::LocalOn(true))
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
    let Data::Other(opaque) = &data else {
        panic!("not opaque");
    };
    let OtherBody::Json(body) = opaque.body() else {
        panic!("not JSON");
    };
    assert!(body.as_object().is_some());
    let state =
        resource::Resource::from_name(&crate::header::ResourceName::new("TuningList").unwrap());
    assert!(matches!(
        state,
        resource::Resource::Other(Other::Unrecognized(_))
    ));
    assert!(matches!(ok(state, "[]"), Data::Other(_)));
}

/// Property Data that is not JSON answers `to_json` with its binary data, whose media type
/// the header declares (M2-103 §6.1.5), and a typed Resource's data is always JSON.
#[test]
fn data_that_is_not_json_is_its_binary_in_place_of_json() {
    let binary = NonJson::octet_stream(vec![1, 2, 3]);
    let data = Data::Other(OtherData::binary(custom_name("X-Blob"), binary.clone()));
    assert_eq!(data.to_json(), Err(&binary));
    assert_eq!(
        data.to_wire(),
        (Some(MediaType::OCTET_STREAM), vec![1, 2, 3])
    );
    assert!(Data::LocalOn(true).to_json().is_ok());
}

/// M2-103 §8.4: the data of a manufacturer's Resource follows the style of Property Exchange
/// names; what a peer sends is read as it is.
///
/// Spec: m2-103/8.4#2
#[test]
fn a_custom_resources_data_takes_only_styled_property_names() {
    let resource = || resource::Custom::new("X-Panel").unwrap();
    for good in [r#"{"lfoSpeed":1,"x-colour":[{"a1":2}]}"#, "7", r#"["a b"]"#] {
        assert!(OtherData::new(resource(), json(good)).is_ok(), "{good}");
    }
    for (bad, name) in [
        (r#"{"lfo_speed":1}"#, "lfo_speed"),
        (r#"{"a":[{"b c":1}]}"#, "b c"),
        (r#"{"a":{"120":1}}"#, "120"),
        (r#"{"x-":1}"#, "x-"),
        (r#"{"\u00e9":1}"#, "é"),
    ] {
        assert_eq!(
            OtherData::new(resource(), json(bad)),
            Err(PropertyStyleError { name: name.into() }),
            "{bad}"
        );
        assert!(Data::decode(resource(), &json(bad)).is_ok(), "{bad}");
    }
}
