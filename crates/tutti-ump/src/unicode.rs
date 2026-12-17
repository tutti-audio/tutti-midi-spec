//! Unicode in Message Fields (M2-104 section 1.8): [`BoundedText`], a UTF-8 string of a bounded byte length kept inline.

use core::fmt;
use core::hash::{Hash, Hasher};
use core::str::FromStr;

/// Why a string is not a [`BoundedText`]. Lengths are in bytes, not characters.
///
/// M2-104 section 1.8 (Unicode in Message Fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum BoundedTextError {
    /// The string is shorter than `min` bytes: empty, for a `min` of 1.
    #[error("{}", TooShort(*min))]
    TooShort {
        /// The fewest bytes the type holds.
        min: usize,
    },
    /// The string is longer than `max` bytes.
    #[error("the text is longer than {max} bytes")]
    TooLong {
        /// The most bytes the type holds.
        max: usize,
    },
    /// The string holds a NUL, which ends a string on a wire that pads with it.
    #[error("the text holds a NUL")]
    Nul,
    /// The string starts with U+FEFF, a byte order mark, which UTF-8 text on a
    /// wire does not carry. U+FEFF later in a string is a zero-width no-break
    /// space and is kept.
    #[error("the text starts with a byte order mark")]
    Bom,
}

/// The text of [`BoundedTextError::TooShort`]: "must not be empty" for a minimum of 1.
struct TooShort(usize);

impl fmt::Display for TooShort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            1 => f.write_str("the text must not be empty"),
            min => write!(f, "the text must be at least {min} bytes"),
        }
    }
}

/// A UTF-8 string of `MIN` to `MAX` bytes with no NUL and no leading byte order
/// mark (U+FEFF), kept inline.
///
/// The bounds are in **bytes**: a multi-byte character counts all its bytes,
/// and one that would straddle `MAX` is refused, never split. Construction
/// never truncates. The storage is an inline `[u8; MAX]` and a `u16` length, so
/// the type needs no allocator, and a `MAX` past `u16::MAX` or a `MIN` above
/// `MAX` fails to compile.
///
/// ```
/// use tutti_ump::unicode::BoundedText;
/// use tutti_ump::unicode::BoundedTextError;
///
/// type Name = BoundedText<1, 8>;
///
/// assert_eq!(Name::new("Rosa").unwrap().as_str(), "Rosa");
/// assert_eq!("".parse::<Name>(), Err(BoundedTextError::TooShort { min: 1 }));
/// assert_eq!("123456789".parse::<Name>(), Err(BoundedTextError::TooLong { max: 8 }));
/// // "é" is two bytes, so four of them are eight and five are ten.
/// assert!(Name::new("éééé").is_ok());
/// assert!(Name::new("ééééé").is_err());
/// // A leading byte order mark is refused; U+FEFF inside the text is kept.
/// assert_eq!("\u{FEFF}a".parse::<Name>(), Err(BoundedTextError::Bom));
/// assert!(Name::new("a\u{FEFF}b").is_ok());
/// ```
///
/// A bound that cannot hold is a compile error:
///
/// ```compile_fail
/// let _ = tutti_ump::unicode::BoundedText::<5, 2>::new("");
/// ```
///
/// ```compile_fail
/// let _ = tutti_ump::unicode::BoundedText::<0, 70_000>::new("");
/// ```
///
/// It is `Copy`, and equals, orders and hashes as its string. It has no `From<&str>` (a conversion
/// can fail) and no `Deref`: [`as_str`](Self::as_str) is the way out.
///
/// With the `serde` feature it serialises as a string and deserialises through
/// [`TryFrom`], so a decoded string out of range is refused.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct BoundedText<const MIN: usize, const MAX: usize> {
    // The bytes come first and are zero past `len`: a string holds no NUL, so the derived order
    // and equality of (bytes, len) are the string's.
    bytes: [u8; MAX],
    len: u16,
}

impl<const MIN: usize, const MAX: usize> BoundedText<MIN, MAX> {
    /// The bounds are valid: `MAX` fits the `u16` length and `MIN <= MAX`.
    const BOUNDS: () = {
        assert!(MAX <= u16::MAX as usize, "BoundedText: MAX must fit a u16");
        assert!(MIN <= MAX, "BoundedText: MIN must not exceed MAX");
    };

    /// The text `text`, or why it is not one; never truncates.
    ///
    /// # Errors
    ///
    /// [`BoundedTextError::Nul`] for a NUL, [`BoundedTextError::Bom`] for a leading U+FEFF,
    /// [`BoundedTextError::TooShort`] under `MIN` bytes, [`BoundedTextError::TooLong`] over
    /// `MAX` bytes.
    pub const fn new(text: &str) -> Result<Self, BoundedTextError> {
        let () = Self::BOUNDS;
        let src = text.as_bytes();
        let len = src.len();
        let mut i = 0;
        while i < len {
            if src[i] == 0 {
                return Err(BoundedTextError::Nul);
            }
            i += 1;
        }
        // U+FEFF is `EF BB BF` in UTF-8.
        if len >= 3 && src[0] == 0xEF && src[1] == 0xBB && src[2] == 0xBF {
            return Err(BoundedTextError::Bom);
        }
        if len < MIN {
            return Err(BoundedTextError::TooShort { min: MIN });
        }
        if len > MAX {
            return Err(BoundedTextError::TooLong { max: MAX });
        }
        let mut bytes = [0; MAX];
        let mut i = 0;
        while i < len {
            bytes[i] = src[i];
            i += 1;
        }
        #[expect(clippy::cast_possible_truncation, reason = "len <= MAX <= u16::MAX")]
        Ok(Self {
            bytes,
            len: len as u16,
        })
    }

    /// The text.
    #[must_use]
    pub const fn as_str(&self) -> &str {
        // `new` is the only constructor and it stores whole `&str` bytes, so
        // this is valid UTF-8; the fallback is unreachable.
        match core::str::from_utf8(self.bytes.split_at(self.len as usize).0) {
            Ok(text) => text,
            Err(_) => "",
        }
    }
}

impl<const MAX: usize> Default for BoundedText<0, MAX> {
    /// The empty text.
    fn default() -> Self {
        let () = Self::BOUNDS;
        Self {
            bytes: [0; MAX],
            len: 0,
        }
    }
}

impl<const MIN: usize, const MAX: usize> FromStr for BoundedText<MIN, MAX> {
    type Err = BoundedTextError;

    /// Agrees with [`BoundedText::new`], and says why a string is refused.
    fn from_str(text: &str) -> Result<Self, BoundedTextError> {
        Self::new(text)
    }
}

impl<const MIN: usize, const MAX: usize> AsRef<[u8]> for BoundedText<MIN, MAX> {
    fn as_ref(&self) -> &[u8] {
        self.as_str().as_bytes()
    }
}

impl<const MIN: usize, const MAX: usize> AsRef<str> for BoundedText<MIN, MAX> {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl<const MIN: usize, const MAX: usize> fmt::Debug for BoundedText<MIN, MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<const MIN: usize, const MAX: usize> fmt::Display for BoundedText<MIN, MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<const MIN: usize, const MAX: usize> Hash for BoundedText<MIN, MAX> {
    /// Hashes as the string does: a derived hash would feed the zero padding and the length.
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

#[cfg(feature = "serde")]
impl<const MIN: usize, const MAX: usize> serde::Serialize for BoundedText<MIN, MAX> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

#[cfg(feature = "serde")]
impl<'de, const MIN: usize, const MAX: usize> serde::Deserialize<'de> for BoundedText<MIN, MAX> {
    /// Reads a string through [`BoundedText::new`], with a visitor that never
    /// allocates, so the no-alloc build reads it too.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor<const MIN: usize, const MAX: usize>;

        impl<const MIN: usize, const MAX: usize> serde::de::Visitor<'_> for Visitor<MIN, MAX> {
            type Value = BoundedText<MIN, MAX>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    f,
                    "a string of {MIN} to {MAX} bytes with no NUL or leading byte order mark"
                )
            }

            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Self::Value, E> {
                text.parse::<BoundedText<MIN, MAX>>().map_err(E::custom)
            }
        }

        deserializer.deserialize_str(Visitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `tutti_test_support::range_contract::check_range_contract` does not fit a string type: it
    // reads a value back through `Into<raw>`, and a `BoundedText` leaves as
    // `as_str`. The cases are pinned in the tests below.
    type Name = BoundedText<1, 8>;

    #[test]
    fn new_and_try_from_agree_on_every_case() {
        let cases = [
            "",
            "a",
            "12345678",
            "123456789",
            "123456é",
            "1234567é",
            "a\0b",
            "\0",
        ];
        for case in cases {
            assert_eq!(Name::new(case), case.parse::<Name>(), "{case:?}");
        }
        assert_eq!("a\0b".parse::<Name>(), Err(BoundedTextError::Nul));
    }

    #[test]
    fn a_leading_byte_order_mark_is_refused_and_one_inside_is_kept() {
        assert_eq!("\u{FEFF}".parse::<Name>(), Err(BoundedTextError::Bom));
        assert_eq!("\u{FEFF}ab".parse::<Name>(), Err(BoundedTextError::Bom));
        assert!(Name::new("\u{FEFF}ab").is_err());
        assert_eq!(Name::new("a\u{FEFF}b").unwrap().as_str(), "a\u{FEFF}b");
        assert_eq!(Name::new("ab\u{FEFF}").unwrap().as_str(), "ab\u{FEFF}");
        // Another character that starts with 0xEF is not a BOM.
        assert!(Name::new("\u{FF21}").is_ok());
        assert!(BoundedText::<0, 8>::new("\u{FEFF}").is_err());
    }

    #[test]
    fn empty_is_refused_under_min_and_kept_at_zero_min() {
        assert_eq!(
            "".parse::<Name>(),
            Err(BoundedTextError::TooShort { min: 1 })
        );
        assert_eq!(BoundedText::<0, 8>::new("").unwrap().as_str(), "");
        assert_eq!(BoundedText::<0, 8>::default().as_str(), "");
    }

    #[test]
    fn exactly_max_bytes_fits_and_one_more_is_too_long() {
        assert_eq!(Name::new("12345678").unwrap().as_str(), "12345678");
        assert_eq!(
            "123456789".parse::<Name>(),
            Err(BoundedTextError::TooLong { max: 8 })
        );
    }

    /// Lengths are bytes: a character that would straddle `MAX` is refused
    /// whole, never cut.
    #[test]
    fn a_multibyte_char_straddling_max_is_refused_not_split() {
        // Seven ASCII bytes plus "é" (two bytes) is nine: the "é" straddles 8.
        assert_eq!(
            "1234567é".parse::<Name>(),
            Err(BoundedTextError::TooLong { max: 8 })
        );
        assert_eq!(Name::new("123456é").unwrap().as_str(), "123456é");
    }

    #[test]
    fn an_interior_nul_is_refused() {
        assert_eq!("a\0b".parse::<Name>(), Err(BoundedTextError::Nul));
        assert_eq!("\0".parse::<Name>(), Err(BoundedTextError::Nul));
    }

    #[test]
    fn it_orders_hashes_and_compares_as_its_string() {
        use core::hash::BuildHasher;
        let a = Name::new("abc").unwrap();
        let b = Name::new("abd").unwrap();
        assert!(a < b);
        assert_eq!(a, Name::new("abc").unwrap());
        assert_ne!(a, b);
        // A shorter string sorts before a longer one it prefixes, as `str` does.
        assert!(Name::new("ab").unwrap() < Name::new("abc").unwrap());
        let hasher = std::collections::hash_map::RandomState::new();
        assert_eq!(hasher.hash_one(a), hasher.hash_one("abc"));
    }

    #[test]
    fn display_and_debug_show_the_string() {
        assert_eq!(std::format!("{}", Name::new("ab").unwrap()), "ab");
        assert_eq!(std::format!("{:?}", Name::new("ab").unwrap()), "\"ab\"");
        assert_eq!(AsRef::<str>::as_ref(&Name::new("ab").unwrap()), "ab");
    }

    #[test]
    fn new_refuses_text_over_the_bound() {
        assert_eq!(
            Name::new("123456789"),
            Err(BoundedTextError::TooLong { max: 8 })
        );
    }

    #[test]
    fn error_text_names_the_bound_in_bytes() {
        assert_eq!(
            BoundedTextError::TooLong { max: 8 }.to_string(),
            "the text is longer than 8 bytes"
        );
        assert_eq!(
            BoundedTextError::TooShort { min: 1 }.to_string(),
            "the text must not be empty"
        );
        assert_eq!(
            BoundedTextError::TooShort { min: 3 }.to_string(),
            "the text must be at least 3 bytes"
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_round_trips_and_refuses_an_out_of_range_decode() {
        let name = Name::new("Rosa").unwrap();
        let json = serde_json::to_string(&name).unwrap();
        assert_eq!(json, "\"Rosa\"");
        assert_eq!(serde_json::from_str::<Name>(&json).unwrap(), name);
        assert!(serde_json::from_str::<Name>("\"\"").is_err());
        assert!(serde_json::from_str::<Name>("\"123456789\"").is_err());
        assert!(serde_json::from_str::<Name>("\"a\\u0000b\"").is_err());
        assert!(serde_json::from_str::<Name>("\"\\ufeffa\"").is_err());
        assert!(serde_json::from_str::<Name>("5").is_err());
    }
}
