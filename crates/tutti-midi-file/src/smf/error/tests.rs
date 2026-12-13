use crate::{SmfParseError, SmfReadError};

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
