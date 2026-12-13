use crate::clip::{BuildError, Part, RefusalError};
use crate::{Tick, TooLargeError};

/// A clip build error names the part it is about, and the size error is the
/// one type of the fact.
#[test]
fn a_clip_build_error_names_its_part() {
    let refused = BuildError::Refused {
        part: Part::Header,
        refusal: RefusalError::Utility,
    };
    assert!(refused.to_string().starts_with("Header: "));
    let interrupted = BuildError::TextInterrupted {
        part: Part::Sequence,
        at: Tick::new(3),
    };
    assert!(interrupted.to_string().starts_with("Sequence: "));
    assert_eq!(
        BuildError::from(TooLargeError).to_string(),
        "a value is too large to write"
    );
}
