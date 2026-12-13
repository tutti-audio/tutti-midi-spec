use crate::smf::read::{ParseError, ReadError};

/// A parse error names its track when it has one, and the byte offset.
#[test]
fn a_parse_error_names_its_track_and_offset() {
    let error = ParseError::ChunkTruncated;
    let with = ReadError::Parse {
        track: Some(2),
        offset: 9,
        error,
    };
    let without = ReadError::Parse {
        track: None,
        offset: 9,
        error,
    };
    assert_eq!(with.to_string(), format!("SMF track 2 at byte 9: {error}"));
    assert_eq!(without.to_string(), format!("SMF at byte 9: {error}"));
}
