//! The Message Text of an ACK or a NAK (M2-101 §5.10.4, §5.11.4): ASCII on the
//! wire, with everything else a JSON `\u` escape.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::str::FromStr;

use crate::escape::{hex_digits, is_plain, push_utf16_escapes, simple_escape};
use tutti_ump::unicode::BoundedTextError;

/// The human-readable text of an ACK or NAK, at most 103 bytes once escaped.
///
/// Characters outside ASCII are sent as `\uXXXX` escapes and read back
/// (M2-101 §5.10.4). The value holds the text itself; it is escaped only when written.
///
/// # Encoding
///
/// M2-101 §5.10.4 (7-Bit Encoding of Message Text) has three rules:
///
/// 1. 7-bit ASCII is supported, with the backslash given the special meaning it
///    has in JSON.
/// 2. A character that is not 7-bit ASCII is converted to UTF-16 and escaped
///    as `\u`, as in JSON.
/// 3. A message should not use ASCII below 0x20 except 0x0A (line feed); other
///    such characters, tab and carriage return among them, should be ignored.
///
/// So the writer escapes `\` as `\\`, every character outside `0x20..=0x7F`
/// other than a line feed as one `\uXXXX` per UTF-16 unit (a character past the
/// Basic Multilingual Plane is a surrogate pair, as in JSON), and the reader
/// undoes both and drops a raw control character that rule 3 says to ignore.
///
/// This differs from the Property Exchange JSON writer in two ways: the text is
/// not a JSON document, so a quote stays as it is; and a line feed is written raw
/// where JSON escapes it. The reader is lenient: a lone surrogate or a malformed
/// escape is kept or replaced, never refused.
///
/// # Length
///
/// A NAK may not exceed the responder's Receivable Maximum SysEx Message Size from
/// Discovery, so the spec calls up to 103 bytes of Message Text safe to send
/// (§5.10.4). 103 is what the smallest receivable size, 128 bytes, leaves after the
/// 25 bytes the rest of the message takes (`F0`, the 13-byte preamble, 10 bytes of
/// status fields, `F7`). The 103 counts the escaped bytes, the ones on the wire.
/// [`new`](Self::new) holds a text to that limit; a text a peer sent longer (because
/// it declared a larger receive size) is read whole.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MessageText(String);

impl MessageText {
    /// The most escaped bytes the spec calls safe to send, 103.
    pub(crate) const MAX_ENCODED: usize = 103;

    /// Creates the text, or returns `None` if its escaped form is longer than 103 bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::management::MessageText;
    ///
    /// let text = MessageText::new("caf\u{e9}").unwrap();
    /// assert_eq!(text.as_str(), "caf\u{e9}");
    /// // Each non-ASCII character takes six bytes once escaped (`\u00e9`).
    /// assert!(MessageText::new(&"\u{e9}".repeat(18)).is_none());
    /// assert!(MessageText::new(&"\u{e9}".repeat(17)).is_some());
    /// ```
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        Self::try_from(text).ok()
    }

    /// Returns the text, unescaped.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns `true` if there is no text.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Appends the escaped text to `out`.
    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        let mut escaped = String::with_capacity(self.0.len());
        for c in self.0.chars() {
            match c {
                '\\' => escaped.push_str("\\\\"),
                '\n' => escaped.push(c),
                c if is_plain(c) => escaped.push(c),
                c => push_utf16_escapes(&mut escaped, c),
            }
        }
        out.extend_from_slice(escaped.as_bytes());
    }

    /// The text of `bytes`, unescaped.
    pub(crate) fn decode(bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes);
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' if push_simple_escape(&mut chars, &mut out) => {}
                '\\' => match chars.peek().copied() {
                    Some('u') => {
                        chars.next();
                        match read_unit(&mut chars) {
                            Some(high @ 0xD800..=0xDBFF) => {
                                // A pair needs its low half right behind it.
                                let mut ahead = chars.clone();
                                let low = (ahead.next() == Some('\\') && ahead.next() == Some('u'))
                                    .then(|| read_unit(&mut ahead))
                                    .flatten()
                                    .filter(|u| (0xDC00..=0xDFFF).contains(u));
                                if let Some(low) = low {
                                    chars = ahead;
                                    out.extend(char::decode_utf16([high, low]).flatten());
                                } else {
                                    out.push(char::REPLACEMENT_CHARACTER);
                                }
                            }
                            Some(unit) => out.push(
                                char::from_u32(u32::from(unit))
                                    .unwrap_or(char::REPLACEMENT_CHARACTER),
                            ),
                            // Not four hex digits: keep what was written.
                            None => out.push_str("\\u"),
                        }
                    }
                    // Not an escape JSON defines: the backslash stands.
                    _ => out.push('\\'),
                },
                // Rule 3: a raw control character is ignored, a line feed not.
                c if c < ' ' && c != '\n' => {}
                c => out.push(c),
            }
        }
        Self(out)
    }
}

impl fmt::Display for MessageText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for MessageText {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl TryFrom<&str> for MessageText {
    type Error = BoundedTextError;

    /// The text, or [`BoundedTextError::TooLong`] with `MAX_ENCODED`
    /// when its escaped form is longer. A message text has no other refusal:
    /// every character has an escape.
    fn try_from(text: &str) -> Result<Self, BoundedTextError> {
        if encoded_len(text) <= Self::MAX_ENCODED {
            Ok(Self(text.to_owned()))
        } else {
            Err(BoundedTextError::TooLong {
                max: Self::MAX_ENCODED,
            })
        }
    }
}

impl FromStr for MessageText {
    type Err = BoundedTextError;

    fn from_str(text: &str) -> Result<Self, BoundedTextError> {
        Self::try_from(text)
    }
}

/// Consumes the one-letter escape that follows a backslash and pushes what it
/// stands for, or leaves the text alone and answers `false`.
fn push_simple_escape(
    chars: &mut core::iter::Peekable<core::str::Chars<'_>>,
    out: &mut String,
) -> bool {
    let Some(c) = chars
        .peek()
        .and_then(|letter| u8::try_from(*letter).ok())
        .and_then(simple_escape)
    else {
        return false;
    };
    chars.next();
    out.push(c);
    true
}

/// Four hex digits as a UTF-16 unit, consuming them only when all four are
/// there.
fn read_unit(chars: &mut core::iter::Peekable<core::str::Chars<'_>>) -> Option<u16> {
    let mut ahead = chars.clone();
    let mut digits = [0u8; 4];
    for digit in &mut digits {
        *digit = u8::try_from(ahead.next()?).ok()?;
    }
    let unit = hex_digits(&digits)?;
    *chars = ahead;
    Some(unit)
}

fn encoded_len(text: &str) -> usize {
    let mut bytes = Vec::new();
    MessageText(text.to_owned()).encode(&mut bytes);
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_text_longer_than_its_encoded_bound_is_refused_with_the_bound() {
        assert_eq!(
            MessageText::try_from("a".repeat(104).as_str()),
            Err(BoundedTextError::TooLong { max: 103 })
        );
    }

    #[test]
    fn a_message_text_displays_and_parses_as_its_text() {
        let text: MessageText = "done".parse().unwrap();
        assert_eq!(text.to_string(), "done");
        assert_eq!(text.as_ref() as &str, "done");
    }
}
