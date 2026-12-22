//! Helpers for the `\uXXXX` escape used in MIDI-CI Message Text (M2-101 §5.10.4) and in
//! Property Exchange JSON strings (M2-103 §6.1.1).
//!
//! Both specifications send a character that is not 7-bit ASCII as UTF-16, each unit
//! written as `\uXXXX`, as in JSON. The rest of each dialect differs: Message Text is
//! not a JSON document (a quote is plain text, a line feed is allowed and every other
//! control character is ignored), while a Property Exchange string value is one (a
//! quote, a backslash and every control character are escaped).

use alloc::string::String;
use core::fmt::Write as _;

/// Returns `true` if `c` is 7-bit ASCII from space to DEL (`0x20..=0x7F`), which both
/// dialects send as it is. A dialect may still escape some of these itself, such as a
/// quote or a backslash.
pub fn is_plain(c: char) -> bool {
    matches!(c, ' '..='\u{7f}')
}

/// Appends `c` to `out` as one `\uXXXX` per UTF-16 unit, in lowercase hex. A character
/// past the Basic Multilingual Plane is written as a surrogate pair.
pub fn push_utf16_escapes(out: &mut String, c: char) {
    let mut units = [0u16; 2];
    for unit in c.encode_utf16(&mut units) {
        // Writing to a `String` cannot fail.
        let _ = write!(out, "\\u{unit:04x}");
    }
}

/// Returns the character that the one-letter escape `\letter` stands for, or `None`
/// if `letter` is not one of `"`, `\`, `/`, `b`, `f`, `n`, `r` and `t` (M2-101 §5.10.4,
/// M2-103 §6.1.1, RFC 8259 §7).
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

/// Returns the UTF-16 unit spelled by four ASCII hex digits of either case, or `None`
/// if `digits` is not exactly four hex digits.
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

    // Both specs say "converted to UTF-16, then escaped as JSON": a character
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
