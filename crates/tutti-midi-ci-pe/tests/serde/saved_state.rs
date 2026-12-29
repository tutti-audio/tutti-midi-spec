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

/// "foobar" is "Zm9vYmFy" in base64 (RFC 4648 section 10).
#[test]
fn the_data_is_text_in_json_and_bytes_in_cbor() {
    let saved = saved(state::Body::octet_stream(b"foobar".to_vec()));
    let json = serde_json::to_value(&saved).unwrap();
    assert_eq!(json["bytes"], "Zm9vYmFy");
    let cbor = ciborium::Value::serialized(&saved).unwrap();
    let is_bytes = |(name, value): &(ciborium::Value, ciborium::Value)| {
        name.as_text() == Some("bytes") && value.as_bytes().is_some_and(|b| b == b"foobar")
    };
    assert!(cbor.as_map().unwrap().iter().any(is_bytes), "{cbor:?}");
}

/// postcard does not say what its values are, so each is read as what it was written as.
#[test]
fn a_state_reads_back_from_postcard() {
    let saved = saved(state::Body::octet_stream(vec![0, 127, 128, 255]));
    let bytes = postcard::to_allocvec(&saved).unwrap();
    assert_eq!(postcard::from_bytes::<SavedState>(&bytes).unwrap(), saved);
}

/// An app may keep a saved state as a flattened part of its own type, in a binary format too.
#[test]
fn a_flattened_state_reads_back_from_cbor() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Preset {
        name: String,
        #[serde(flatten)]
        saved: SavedState,
    }
    let saved = saved(state::Body::octet_stream(vec![0, 127, 128, 255]));
    let name = "Bass".to_owned();
    let mut cbor = Vec::new();
    ciborium::into_writer(
        &Preset {
            name,
            saved: saved.clone(),
        },
        &mut cbor,
    )
    .unwrap();
    let back: Preset = ciborium::from_reader(&cbor[..]).unwrap();
    assert_eq!((back.name.as_str(), back.saved), ("Bass", saved));
}

#[test]
fn the_document_names_each_part() {
    let state = state::Body::binary(MediaType::new("audio/wav").unwrap(), vec![9])
        .unwrap()
        .with_timestamp(UnixSeconds::new(5).unwrap());
    assert_eq!(
        serde_json::to_string(&saved(state)).unwrap(),
        r#"{"device":{"manufacturer":[66,0,0],"family_code":1,"family_member_code":7,"software_revision_level":[1,2,3,4]},"state_id":"fullState","rev":null,"timestamp":5,"media_type":"audio/wav","bytes":"CQ=="}"#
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
        (r#""bytes":"AQ==""#, r#""bytes":"?""#, "not base64 text"),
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
        .replace(r#""bytes":"AQ==""#, r#""bytes":"ew==""#);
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
