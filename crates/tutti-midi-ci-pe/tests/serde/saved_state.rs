//! A saved state is the value an app stores: the device it came from, the state's
//! id, and what the device gave (M2-111 §3.1.1).
use tutti_midi_ci_pe::header;
use tutti_midi_ci_pe::header::MediaType;
use tutti_midi_ci_pe::resource::state;
use tutti_midi_ci_pe::resource::state::SavedState;
use tutti_midi_ci_pe::resource::state::StateId;
use tutti_midi_ci_pe::resource::state::StateRev;
use tutti_midi_ci_pe::resource::state::UnixSeconds;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};
use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};

fn device() -> IdentityReply {
    IdentityReply {
        manufacturer: ManufacturerId::new([0x42, 0, 0]).unwrap(),
        family_code: U14::from_le_bytes([1, 0]).unwrap(),
        family_member_code: U14::from_le_bytes([7, 0]).unwrap(),
        software_revision_level: SoftwareRevisionLevel::from(
            [1, 2, 3, 4].map(|raw| U7::new(raw).unwrap()),
        ),
    }
}

fn saved(state: state::Body) -> SavedState {
    SavedState::new(device(), StateId::new("fullState").unwrap(), state)
}

fn round_trip(saved: &SavedState) -> SavedState {
    serde_json::from_str(&serde_json::to_string(saved).unwrap()).unwrap()
}

/// Spec: m2-111/3.1.1#3
#[test]
fn a_binary_state_reads_back_with_its_device_revision_and_time() {
    let state = state::Body::octet_stream(vec![0, 127, 128, 255])
        .with_state_rev(StateRev::from("buui890adj"))
        .with_timestamp(UnixSeconds::new(1_586_786_400).unwrap());
    let saved = saved(state);
    assert_eq!(round_trip(&saved), saved);
}

#[test]
fn a_json_state_reads_back_as_json() {
    let json = header::Json::try_from(br#"{"a":[1,2]}"#.as_slice()).unwrap();
    let saved = saved(state::Body::json(json));
    let back = round_trip(&saved);
    assert_eq!(back, saved);
    assert_eq!(back.state().to_wire().0, None);
}

#[test]
fn the_document_names_each_part() {
    let state = state::Body::binary(MediaType::new("audio/wav").unwrap(), vec![9])
        .unwrap()
        .with_timestamp(UnixSeconds::new(5).unwrap());
    assert_eq!(
        serde_json::to_string(&saved(state)).unwrap(),
        r#"{"device":{"manufacturer":[66,0,0],"family_code":1,"family_member_code":7,"software_revision_level":[1,2,3,4]},"state_id":"fullState","rev":null,"timestamp":5,"media_type":"audio/wav","bytes":[9]}"#
    );
}

#[test]
fn a_document_that_breaks_a_rule_of_its_parts_is_refused() {
    let good = serde_json::to_string(&saved(state::Body::octet_stream(vec![1]))).unwrap();
    for (from, to, says) in [
        (
            r#""state_id":"fullState""#,
            r#""state_id":"no-way""#,
            "not a state id",
        ),
        (
            r#""media_type":"application/octet-stream""#,
            r#""media_type":"""#,
            "not a media type",
        ),
        (r#""timestamp":null"#, r#""timestamp":-1"#, "invalid value"),
    ] {
        assert!(good.contains(from), "{good}");
        let bad = good.replace(from, to);
        let error = serde_json::from_str::<SavedState>(&bad).unwrap_err();
        assert!(error.to_string().contains(says), "{bad}: {error}");
    }
}

/// The state's bytes that do not read back say why: the cause of the refusal is
/// in the document error's text, since a serde error keeps only its text.
#[test]
fn bytes_that_are_not_the_state_name_their_cause() {
    let good = serde_json::to_string(&saved(state::Body::octet_stream(vec![1]))).unwrap();
    let bad = good
        .replace(
            r#""media_type":"application/octet-stream""#,
            r#""media_type":null"#,
        )
        .replace(r#""bytes":[1]"#, r#""bytes":[123]"#);
    assert_ne!(bad, good);
    let error = serde_json::from_str::<SavedState>(&bad).unwrap_err();
    assert!(error.to_string().contains("do not read back"), "{error}");
    assert!(
        error
            .to_string()
            .contains("not JSON of the Property Exchange form"),
        "{error}"
    );
}
