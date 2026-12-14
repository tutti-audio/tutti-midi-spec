//! The grammar of the Header Data and Property Data scalars of Property Exchange.

use tutti_midi_ci_pe::header;
use tutti_midi_ci_pe::header::Extra;
use tutti_midi_ci_pe::header::ExtraError;
use tutti_midi_ci_pe::header::PartialError;
use tutti_midi_ci_pe::header::PartialValue;

// M2-103 §7.1.1, §10: one JSON value type reads and writes both: a header property
// and a change of a Partial Set are scalars, Property Data is anything.
#[test]
fn a_header_property_and_a_change_are_scalars_of_the_one_json_type() {
    let mut extra = Extra::default();
    let name = tutti_midi_ci_pe::header::PropertyName::new("x-a").unwrap();
    assert_eq!(
        extra.insert(name.clone(), header::Json::Array(vec![])),
        Err(ExtraError::NotScalar)
    );
    assert_eq!(
        extra.insert(name.clone(), header::Json::Null),
        Err(ExtraError::NotScalar)
    );
    assert!(extra.insert(name, header::Json::Integer(1)).is_ok());
    assert_eq!(
        PartialValue::try_from(&header::Json::Object(header::Object::new())),
        Err(PartialError::NotAChange)
    );
    // The grammar of Header Data has no whitespace and no nesting; Property Data has both.
    assert!(header::Data::try_from(br#"{"resource": "A"}"#.as_slice()).is_err());
    assert!(header::Data::try_from(br#"{"resource":"A","x-n":[1]}"#.as_slice()).is_err());
    assert!(header::Json::try_from(br#"{"resource": "A", "x-n": [1]}"#.as_slice()).is_ok());
}
