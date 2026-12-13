use crate::smf::Kind;
use crate::smf::header::UnknownFormat;

/// SMF 1.0 section 2.1: the format words 0, 1 and 2 are the named formats
/// and every other word is kept as it is, so a word reads and writes back
/// to itself.
#[test]
fn every_format_word_round_trips() {
    assert_eq!(Kind::from_word(0), Kind::Format0);
    assert_eq!(Kind::from_word(1), Kind::Format1);
    assert_eq!(Kind::from_word(2), Kind::Format2(None));
    for word in [0, 1, 2, 3, 4, 0x1234, u16::MAX] {
        assert_eq!(Kind::from_word(word).word(), word);
    }
    assert_eq!(Kind::from_word(3), Kind::Format2(UnknownFormat::new(3)));
}
