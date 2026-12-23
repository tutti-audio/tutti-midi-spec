//! The character code set of lyric text (RP-026 section 5): the set in effect,
//! its `{@code_set}` tags and byte order marks, and the bytes of an event as
//! text.

use alloc::string::String;
use alloc::vec::Vec;

/// The character code set in effect, which holds from one lyric event to the
/// next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CodeSet {
    /// No tag yet: RP-026 gives the ANSI set.
    #[default]
    Default,
    /// `{@LATIN}`: the ANSI set.
    Latin,
    /// `{@JP}`: MS-Kanji (Shift-JIS).
    Japanese,
    /// Unicode, by a UTF-8 byte order mark.
    Utf8,
    /// Unicode, by the byte order mark `FF FE`.
    Utf16Le,
    /// Unicode, by the byte order mark `FE FF`.
    Utf16Be,
    /// A set RP-026 does not define: lyrics are ignored until a defined one.
    Undefined,
}

/// The text of one lyric event, and what was met on the way to it.
#[derive(Debug, Default)]
pub(super) struct Decoded {
    /// The text in the sets the event was in, the tags and marks taken out.
    pub(super) text: String,
    /// The event had a `{@code_set}` tag.
    pub(super) tagged: bool,
    /// Some of the event is in a set RP-026 does not define, and is left out.
    pub(super) undefined: bool,
    /// Bytes with no tag that are also UTF-8 were read as ANSI.
    pub(super) utf8_as_ansi: bool,
    /// Some bytes are no character of their set.
    pub(super) invalid: bool,
}

/// Reads the bytes of a lyric event, starting in `set` and leaving `set` as the
/// event leaves it.
pub(super) fn decode(mut bytes: &[u8], set: &mut CodeSet) -> Decoded {
    let mut out = Decoded::default();
    // A tag is ASCII even where the set it ends is not.
    if matches!(set, CodeSet::Utf16Le | CodeSet::Utf16Be) && bytes.starts_with(b"{@") {
        *set = CodeSet::Default;
    }
    loop {
        for (mark, marked) in [
            (&[0xFF, 0xFE][..], CodeSet::Utf16Le),
            (&[0xFE, 0xFF][..], CodeSet::Utf16Be),
            (&[0xEF, 0xBB, 0xBF][..], CodeSet::Utf8),
        ] {
            if let Some(rest) = bytes.strip_prefix(mark) {
                (bytes, *set) = (rest, marked);
            }
        }
        let tag = find_tag(bytes, *set);
        let text = tag.as_ref().map_or(bytes, |tag| &bytes[..tag.start]);
        read(text, *set, &mut out);
        let Some(tag) = tag else {
            return out;
        };
        *set = match &tag.name[..] {
            b"LATIN" | b"Latin" | b"latin" => CodeSet::Latin,
            b"JP" | b"Jp" | b"jp" => CodeSet::Japanese,
            _ => CodeSet::Undefined,
        };
        out.tagged = true;
        out.undefined |= *set == CodeSet::Undefined;
        bytes = &bytes[tag.end..];
    }
}

/// A `{@code_set}` tag: where it is and the name in it.
struct Tag {
    start: usize,
    end: usize,
    name: Vec<u8>,
}

/// The first `{@code_set}` tag of `bytes`, read a character of `set` at a time,
/// so that a byte of a longer character is never taken for a brace. A brace
/// after a backslash is a display character (RP-026 section 3), and a tag with
/// no `}` is none. Each character is read at most twice, however many tags no
/// `}` closes.
fn find_tag(bytes: &[u8], set: CodeSet) -> Option<Tag> {
    let mut at = 0;
    // The ASCII character at `at`, if it is one, and the length of the character.
    let unit = |at: usize| -> Option<(Option<u8>, usize)> {
        let first = *bytes.get(at)?;
        Some(match set {
            CodeSet::Utf16Le | CodeSet::Utf16Be => {
                let second = *bytes.get(at + 1)?;
                let (low, high) = if set == CodeSet::Utf16Le {
                    (first, second)
                } else {
                    (second, first)
                };
                ((high == 0 && low.is_ascii()).then_some(low), 2)
            }
            // A Shift-JIS lead byte takes the byte after it.
            CodeSet::Japanese if matches!(first, 0x81..=0x9F | 0xE0..=0xFC) => (None, 2),
            _ => (first.is_ascii().then_some(first), 1),
        })
    };
    while let Some((c, len)) = unit(at) {
        let next = unit(at + len);
        if c == Some(b'\\') {
            at += len + next.map_or(0, |n| n.1);
            continue;
        }
        if c == Some(b'{')
            && let Some((Some(b'@'), marker)) = next
        {
            let mut end = at + len + marker;
            let mut name = Vec::new();
            while let Some((c, len)) = unit(end) {
                end += len;
                match c {
                    Some(b'}') => {
                        return Some(Tag {
                            start: at,
                            end,
                            name,
                        });
                    }
                    Some(c) => name.push(c),
                    None => name.push(0),
                }
            }
            // No `}` from here to the end, so no later `{@` has one either.
            return None;
        }
        at += len;
    }
    None
}

/// Appends `bytes`, which are in `set`, to the text.
fn read(bytes: &[u8], set: CodeSet, out: &mut Decoded) {
    if bytes.is_empty() {
        return;
    }
    match set {
        CodeSet::Default | CodeSet::Latin => {
            out.utf8_as_ansi |=
                set == CodeSet::Default && !bytes.is_ascii() && str::from_utf8(bytes).is_ok();
            for &byte in bytes {
                match ansi(byte) {
                    Some(c) => out.text.push(c),
                    None => out.invalid = true,
                }
            }
        }
        // MS-Kanji is the Encoding Standard's Shift_JIS, Windows code page 932.
        CodeSet::Japanese => {
            match encoding_rs::SHIFT_JIS.decode_without_bom_handling_and_without_replacement(bytes)
            {
                Some(text) => out.text.push_str(&text),
                None => out.invalid = true,
            }
        }
        CodeSet::Utf8 => match str::from_utf8(bytes) {
            Ok(text) => out.text.push_str(text),
            Err(_) => out.invalid = true,
        },
        CodeSet::Utf16Le | CodeSet::Utf16Be => {
            let (pairs, rest) = bytes.as_chunks::<2>();
            out.invalid |= !rest.is_empty();
            let units = pairs.iter().map(|&pair| {
                if set == CodeSet::Utf16Le {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            });
            for c in char::decode_utf16(units) {
                match c {
                    Ok(c) => out.text.push(c),
                    Err(_) => out.invalid = true,
                }
            }
        }
        CodeSet::Undefined => out.undefined = true,
    }
}

/// The character of a byte in the ANSI set of the Western European languages,
/// Windows code page 1252: ISO 8859-1 but for `80` to `9F`, five of which it
/// leaves undefined.
fn ansi(byte: u8) -> Option<char> {
    const HIGH: &str = "\u{20AC}\0\u{201A}\u{192}\u{201E}\u{2026}\u{2020}\u{2021}\u{2C6}\u{2030}\
                        \u{160}\u{2039}\u{152}\0\u{17D}\0\0\u{2018}\u{2019}\u{201C}\u{201D}\u{2022}\
                        \u{2013}\u{2014}\u{2DC}\u{2122}\u{161}\u{203A}\u{153}\0\u{17E}\u{178}";
    match byte {
        0x80..=0x9F => HIGH
            .chars()
            .nth(usize::from(byte - 0x80))
            .filter(|&c| c != '\0'),
        _ => Some(char::from(byte)),
    }
}
