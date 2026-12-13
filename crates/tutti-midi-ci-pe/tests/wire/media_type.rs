//! How a Media Type is matched (M2-103 §7.5; RFC 6838 §4.3: parameters follow the `;`).

use tutti_midi_ci_pe::header::MediaType;

fn media(text: &str) -> MediaType {
    MediaType::new(text).unwrap()
}

#[test]
fn types_match_on_type_and_subtype_whatever_their_case_and_parameters() {
    let json = media("application/json");
    assert!(json.same_type(&media("Application/JSON")));
    assert!(json.same_type(&media("application/json; charset=utf-8")));
    assert!(json.same_type(&media("application/json ;v=1")));
    assert!(!json.same_type(&media("application/octet-stream")));
    assert!(!json.same_type(&media("application/jsonx")));
}

#[test]
fn only_application_json_is_json_whatever_its_case_and_parameters() {
    assert!(media("APPLICATION/JSON; charset=utf-8").is_json());
    assert!(!media("text/json").is_json());
}
