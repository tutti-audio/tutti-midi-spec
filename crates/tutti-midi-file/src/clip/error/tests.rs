use crate::Tick;
use crate::clip::{BuildError, Part, Unsupported};

/// A clip build error names the part it is about, and the size error is the
/// one type of the fact.
#[test]
fn a_clip_build_error_names_its_part() {
    let refused = BuildError::Unsupported {
        part: Part::ConfigurationHeader,
        message: Unsupported::Utility,
    };
    assert!(refused.to_string().starts_with("ConfigurationHeader: "));
    let interrupted = BuildError::TextInterrupted {
        part: Part::SequenceData,
        tick: Tick::new(3),
    };
    assert!(interrupted.to_string().starts_with("SequenceData: "));
    assert_eq!(
        BuildError::TooLarge.to_string(),
        "a value is too large to write"
    );
}
