use crate::{
    ClipBuildError, ClipPart, ClipRefusalError, SmfParseError, SmfReadError, Tick, TooLargeError,
};

/// A parse error names its track when it has one, and the byte offset.
#[test]
fn a_parse_error_names_its_track_and_offset() {
    let cause = SmfParseError::ChunkCutOff;
    let with = SmfReadError::Parse {
        track: Some(2),
        offset: 9,
        cause,
    };
    let without = SmfReadError::Parse {
        track: None,
        offset: 9,
        cause,
    };
    assert_eq!(with.to_string(), format!("SMF track 2 at byte 9: {cause}"));
    assert_eq!(without.to_string(), format!("SMF at byte 9: {cause}"));
}

/// A clip build error names the part it is about, and the size error is the
/// one type of the fact.
#[test]
fn a_clip_build_error_names_its_part() {
    let refused = ClipBuildError::Refused {
        part: ClipPart::Header,
        refusal: ClipRefusalError::Utility,
    };
    assert!(refused.to_string().starts_with("Header: "));
    let interrupted = ClipBuildError::TextInterrupted {
        part: ClipPart::Sequence,
        at: Tick::new(3),
    };
    assert!(interrupted.to_string().starts_with("Sequence: "));
    assert_eq!(
        ClipBuildError::from(TooLargeError).to_string(),
        "larger than the writer holds"
    );
}
