//! Tests of JSONSchema.

use crate::resource::Defined;
use crate::testing::*;

/// Spec: m2-103/14.4#4, m2-103/14.4.2#1
// M2-105 §5.1 Table 24: JSONSchema is a JSON Schema, an object.
#[test]
fn json_schema_is_an_object() {
    let text = r#"{"$schema":"http://json-schema.org/draft-04/schema#","type":"object",
        "properties":{"audioOut":{"type":"string","enum":["USB","line"]}}}"#;
    let crate::property::Data::JsonSchema(schema) = round_trips(Defined::JsonSchema, text) else {
        panic!("not JSONSchema");
    };
    assert!(schema.as_object().get("properties").is_some());
    assert!(decode(Defined::JsonSchema, "[]").is_err());
}
