//! The grammar of the Header Data and Property Data scalars of Property Exchange.

use tutti_midi_ci_pe::header::{
    PartialError, PartialValue, PeExtra, PeExtraError, PeHeader, PeJson, PeObject,
};

// M2-103 §7.1.1, §10: one JSON value type reads and writes both: a header property
// and a change of a Partial Set are scalars, Property Data is anything.
#[test]
fn a_header_property_and_a_change_are_scalars_of_the_one_json_type() {
    let mut extra = PeExtra::default();
    let name = tutti_midi_ci_pe::header::PropertyName::new("x-a").unwrap();
    assert_eq!(
        extra.insert(name.clone(), PeJson::Array(vec![])),
        Err(PeExtraError::NotScalar)
    );
    assert_eq!(
        extra.insert(name.clone(), PeJson::Null),
        Err(PeExtraError::NotScalar)
    );
    assert!(extra.insert(name, PeJson::Integer(1)).is_ok());
    assert_eq!(
        PartialValue::try_from(&PeJson::Object(PeObject::new())),
        Err(PartialError::NotAChange)
    );
    // The grammar of Header Data has no whitespace and no nesting; Property Data has both.
    assert!(PeHeader::try_from(br#"{"resource": "A"}"#.as_slice()).is_err());
    assert!(PeHeader::try_from(br#"{"resource":"A","x-n":[1]}"#.as_slice()).is_err());
    assert!(PeJson::try_from(br#"{"resource": "A", "x-n": [1]}"#.as_slice()).is_ok());
}
