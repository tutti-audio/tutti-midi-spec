use alloc::string::String;
use tutti_midi_derive::CheckedText;

use crate::header;

// Owned: the type has no bound, or counts characters, which no byte-bounded
// `Text` expresses.
/// A string a Resource requires: not empty (M2-103 §8.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
/// A string that a Resource requires, so it is never empty (M2-103 §8.3).
///
/// Titles and names in the data of Resources are of this type.
///
/// # Examples
///
/// An empty string is refused:
///
/// ```
/// use tutti_midi_ci_pe::property::Text;
///
/// assert_eq!(Text::new("Grand Piano").unwrap().as_str(), "Grand Piano");
/// assert!(Text::new("").is_none());
/// ```
#[checked_text(error = header::TextError, check = |t| if t.is_empty() { Err(header::TextError::Empty) } else { Ok(()) })]
pub struct Text(String);

/// `text` of 1 to `max` characters.
pub(crate) fn chars_between(text: &str, max: usize) -> Result<(), header::TextError> {
    match text.chars().count() {
        0 => Err(header::TextError::Empty),
        n if n > max => Err(header::TextError::TooManyChars { max }),
        _ => Ok(()),
    }
}
