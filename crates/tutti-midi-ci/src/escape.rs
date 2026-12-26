//! Writing text that is not plain ASCII as `\uXXXX`, as JSON does (M2-101 §5.10.4, M2-103 §6.1.1).
//!
//! Both MIDI-CI's message text and Property Exchange's JSON send such characters this way. The two
//! differ otherwise: message text is not JSON, so a quote stays as it is.

use alloc::string::String;
use core::fmt::Write as _;

/// Returns `true` if `c` can be sent as it is: ASCII from space to DEL (`0x20..=0x7F`).
///
/// A dialect may still escape a quote or a backslash itself.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::escape::is_plain;
///
/// assert!(is_plain('A'));
/// assert!(!is_plain('é'));
/// assert!(!is_plain('\n'));
/// ```
pub fn is_plain(c: char) -> bool {
    matches!(c, ' '..='\u{7f}')
}

/// Appends `c` to `out` as `\uXXXX`, in lowercase hex. A character past the Basic Multilingual
/// Plane takes two.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::escape::push_utf16_escapes;
///
/// let mut out = String::new();
/// push_utf16_escapes(&mut out, '♪');
/// assert_eq!(out, "\\u266a");
/// out.clear();
/// push_utf16_escapes(&mut out, '𝄞'); // two UTF-16 units
/// assert_eq!(out, "\\ud834\\udd1e");
/// ```
pub fn push_utf16_escapes(out: &mut String, c: char) {
    let mut units = [0u16; 2];
    for unit in c.encode_utf16(&mut units) {
        // Writing to a `String` cannot fail.
        let _ = write!(out, "\\u{unit:04x}");
    }
}

/// Returns the character `\letter` stands for, or `None` if it is not one of `"`, `\`, `/`, `b`,
/// `f`, `n`, `r` and `t` (M2-101 §5.10.4, M2-103 §6.1.1, RFC 8259 §7).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::escape::simple_escape;
///
/// assert_eq!(simple_escape(b'n'), Some('\n'));
/// assert_eq!(simple_escape(b'x'), None);
/// ```
pub fn simple_escape(letter: u8) -> Option<char> {
    Some(match letter {
        b'"' => '"',
        b'\\' => '\\',
        b'/' => '/',
        b'b' => '\u{8}',
        b'f' => '\u{c}',
        b'n' => '\n',
        b'r' => '\r',
        b't' => '\t',
        _ => return None,
    })
}

/// Returns the number written by exactly four hex digits, in either case.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::escape::hex_digits;
///
/// assert_eq!(hex_digits(b"266a"), Some(0x266A));
/// assert_eq!(hex_digits(b"26"), None);
/// ```
pub fn hex_digits(digits: &[u8]) -> Option<u16> {
    if digits.len() != 4 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u16::from_str_radix(core::str::from_utf8(digits).ok()?, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn escaped(c: char) -> String {
        let mut out = String::new();
        push_utf16_escapes(&mut out, c);
        out
    }

    // M2-101 §5.10.4 and M2-103 §6.1.1 examples: the note sign is `♪`.
    /// Spec: m2-101/5.10.4#4, m2-103/6.1.1#2
    #[test]
    fn a_character_outside_ascii_is_one_u_escape_of_its_utf16_unit() {
        assert_eq!(escaped('\u{266a}'), "\\u266a");
        assert_eq!(escaped('\u{6b8b}'), "\\u6b8b");
    }

    // Both specs escape as JSON does, over the UTF-16 form of the text: a character
    // past the Basic Multilingual Plane is a surrogate pair.
    /// Spec: m2-101/5.10.4#4, m2-103/6.1.1#2
    #[test]
    fn a_character_past_the_bmp_is_a_surrogate_pair_of_two_escapes() {
        assert_eq!(escaped('\u{1d11e}'), "\\ud834\\udd1e");
    }

    // RFC 8259 §7, which both specs adopt: eight letters stand for a character.
    #[test]
    fn the_eight_json_escape_letters_stand_for_their_characters() {
        let table = [
            (b'"', '"'),
            (b'\\', '\\'),
            (b'/', '/'),
            (b'b', '\u{8}'),
            (b'f', '\u{c}'),
            (b'n', '\n'),
            (b'r', '\r'),
            (b't', '\t'),
        ];
        for (letter, c) in table {
            assert_eq!(simple_escape(letter), Some(c));
        }
        assert_eq!(simple_escape(b'u'), None);
        assert_eq!(simple_escape(b'x'), None);
    }

    // The specs write the escapes in both cases (`残`, `ノ`).
    #[test]
    fn four_hex_digits_of_either_case_are_a_unit_and_anything_else_is_not() {
        assert_eq!(hex_digits(b"6B8b"), Some(0x6b8b));
        assert_eq!(hex_digits(b"266a"), Some(0x266a));
        assert_eq!(hex_digits(b"26g6"), None);
        assert_eq!(hex_digits(b"266"), None);
    }

    #[test]
    fn plain_is_space_to_del() {
        assert!(is_plain(' ') && is_plain('~') && is_plain('\u{7f}'));
        assert!(!is_plain('\n') && !is_plain('\u{80}'));
    }
}
