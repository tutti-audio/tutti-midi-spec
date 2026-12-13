use crate::{ClipBuildError, ClipPart, ClipRefusalError, Tick, TooLargeError};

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
