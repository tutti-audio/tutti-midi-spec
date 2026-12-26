//! The text types of a header's properties, each with the limit M2-103 sets on it (M2-103
//! §6.1, §7.1.1 to §7.5, §8.4, §8.5 and §11.1).

use alloc::string::String;
use core::convert::Infallible;

use tutti_midi_derive::CheckedText;

use tutti_ump::unicode::BoundedText;
use tutti_ump::unicode::BoundedTextError;

use super::write::escaped_len;

/// Why a text does not fit one of the header's text types (M2-103 §7.1.1).
///
/// # Examples
///
/// A Resource name has no spaces:
///
/// ```
/// use tutti_midi_ci_pe::header::{ResourceName, TextError};
///
/// let error = ResourceName::try_from("Channel List").unwrap_err();
/// assert!(matches!(error, TextError::Character { .. }));
/// assert_eq!(ResourceName::try_from("X-"), Err(TextError::Empty));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum TextError {
    /// The text is empty where at least one character is needed.
    #[error("the text is empty")]
    Empty,
    /// The text is longer than `max` bytes. For a [`Message`], bytes are counted after escaping.
    #[error("the text is longer than {max} bytes")]
    TooLong {
        /// The most bytes allowed.
        max: usize,
    },
    /// The text has more than `max` characters. Some standard Resources limit characters instead of
    /// bytes.
    #[error("the text has more than {max} characters")]
    TooManyChars {
        /// The most characters allowed.
        max: usize,
    },
    /// The text has a character that is not allowed.
    #[error("the text holds a character outside {allowed}")]
    Character {
        /// The characters that are allowed.
        allowed: &'static str,
    },
    /// The text lacks a prefix it must start with, or has nothing after it.
    #[error("the text is not `{prefix}` and a name")]
    NotPrefixed {
        /// The prefix.
        prefix: &'static str,
    },
    /// The length or content rule that every bounded text shares was broken.
    #[error(transparent)]
    Bounded(#[from] BoundedTextError),
}

/// Why a text is not a [`PropertyName`] (M2-103 §7.1.1).
///
/// # Examples
///
/// A name made only of digits is refused:
///
/// ```
/// use tutti_midi_ci_pe::header::{PropertyName, PropertyNameError};
///
/// assert_eq!(PropertyName::try_from("x-12"), Err(PropertyNameError::AllDigits));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum PropertyNameError {
    /// A rule that every header text has was broken.
    #[error(transparent)]
    Text(#[from] TextError),
    /// The name is all digits, after an `x-` prefix if it has one (M2-103 §6.1).
    #[error("the name is all digits")]
    AllDigits,
}

impl From<Infallible> for TextError {
    fn from(never: Infallible) -> Self {
        match never {}
    }
}

impl From<Infallible> for PropertyNameError {
    fn from(never: Infallible) -> Self {
        match never {}
    }
}

impl From<BoundedTextError> for PropertyNameError {
    fn from(error: BoundedTextError) -> Self {
        Self::Text(error.into())
    }
}

/// A non-empty sequence of ASCII letters and digits.
fn alphanumeric(body: &str) -> Result<(), TextError> {
    if body.is_empty() {
        return Err(TextError::Empty);
    }
    if !body.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(TextError::Character {
            allowed: "ASCII letters and digits",
        });
    }
    Ok(())
}

/// The name of a Resource, such as `DeviceInfo` (M2-103 §8.4, Table 13).
///
/// It is 1 to 36 ASCII letters and digits. A manufacturer's own Resource is `X-` and 1 to 34 of
/// them.
///
/// # Examples
///
/// A standard name, a manufacturer's own, and one that is refused:
///
/// ```
/// use tutti_midi_ci_pe::header::ResourceName;
///
/// assert_eq!(ResourceName::new("DeviceInfo").unwrap().as_str(), "DeviceInfo");
/// assert!(ResourceName::new("X-MyPads").is_some());
/// assert!(ResourceName::new("my_pads").is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = TextError, check = |t| alphanumeric(t.strip_prefix("X-").unwrap_or(t)))]
pub struct ResourceName(BoundedText<1, 36>);

/// Which entry of a Resource, for one that has several (M2-103 §8.5, Table 13).
///
/// It is 1 to 36 ASCII letters, digits or `_`.
///
/// # Examples
///
/// A hyphen is not allowed:
///
/// ```
/// use tutti_midi_ci_pe::header::ResourceId;
///
/// assert!(ResourceId::new("bank_a").is_some());
/// assert!(ResourceId::new("bank-a").is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = TextError, check = |t| alphabet(t, |b| b.is_ascii_alphanumeric() || b == b'_', "ASCII letters, digits and `_`"))]
pub struct ResourceId(BoundedText<1, 36>);

/// The id of one Subscription (M2-103 §11.1, Table 39).
///
/// It is 1 to 8 characters of `a-z`, `0-9` and `_`.
///
/// # Examples
///
/// Capital letters and a ninth character are refused:
///
/// ```
/// use tutti_midi_ci_pe::header::SubscribeId;
///
/// assert!(SubscribeId::new("sub_328").is_some());
/// assert!(SubscribeId::new("Sub328").is_none());
/// assert!(SubscribeId::new("abcdefghi").is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = TextError, check = |t| alphabet(t, |b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'), "`a-z`, `0-9` and `_`"))]
pub struct SubscribeId(BoundedText<1, 8>);

/// `text` made only of the bytes `allowed` accepts, which `named` describes in
/// the error.
///
/// # Errors
///
/// [`TextError::Character`] naming `named` when a byte is not allowed.
fn alphabet(text: &str, allowed: fn(u8) -> bool, named: &'static str) -> Result<(), TextError> {
    if text.bytes().all(allowed) {
        Ok(())
    } else {
        Err(TextError::Character { allowed: named })
    }
}

/// The name of a header property (M2-103 §6.1, §6.1.4 and §7.1.1).
///
/// It is 1 to 20 ASCII letters and digits, not all digits. A manufacturer's own property starts
/// with `x-`, and the prefix counts in the 20.
///
/// # Examples
///
/// A manufacturer's property:
///
/// ```
/// use tutti_midi_ci_pe::header::PropertyName;
///
/// assert!(PropertyName::new("x-pressure").is_some());
/// assert!(PropertyName::new("120").is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(
    error = PropertyNameError,
    check = |t| {
    let body = t.strip_prefix("x-").unwrap_or(t);
    alphanumeric(body)?;
    if body.bytes().all(|b| b.is_ascii_digit()) {
        return Err(PropertyNameError::AllDigits);
    }
    Ok(())
}
)]
pub struct PropertyName(BoundedText<1, 20>);

/// The type of data that is not JSON, such as `audio/midi` (M2-103 §7.5, Table 16).
///
/// It is 1 to 75 printable ASCII characters.
///
/// # Examples
///
/// Telling JSON apart from other data:
///
/// ```
/// use tutti_midi_ci_pe::header::MediaType;
///
/// let kind = MediaType::new("application/json; charset=utf-8").unwrap();
/// assert!(kind.is_json());
/// assert!(!MediaType::OCTET_STREAM.is_json());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = TextError, check = |t| alphabet(t, |b| matches!(b, b' '..=b'~'), "printable ASCII"))]
pub struct MediaType(BoundedText<1, 75>);

const fn is_valid_media_type(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > 75 {
        return false;
    }
    let mut i = 0;
    while i < bytes.len() {
        if !matches!(bytes[i], b' '..=b'~') {
            return false;
        }
        i += 1;
    }
    true
}

impl MediaType {
    /// The media type of a literal, checked when it is a constant: a compile error unless
    /// `text` is 1 to 75 printable ASCII characters.
    const fn literal(text: &'static str) -> Self {
        assert!(is_valid_media_type(text), "not a media type");
        let Ok(text) = BoundedText::new(text) else {
            panic!("a media type fits its bounds");
        };
        Self(text)
    }

    /// `application/json`, the type of data unless a Resource lists others (M2-103 §8.3).
    pub const JSON: Self = Self::literal("application/json");

    /// `application/octet-stream`, for data that no format name fits.
    pub const OCTET_STREAM: Self = Self::literal("application/octet-stream");

    /// Returns whether this is `application/json`.
    ///
    /// Case and parameters such as `; charset=utf-8` do not matter.
    ///
    /// # Examples
    ///
    /// A look-alike subtype is not JSON:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::MediaType;
    ///
    /// assert!(MediaType::new("Application/JSON").unwrap().is_json());
    /// assert!(!MediaType::new("application/jsonx").unwrap().is_json());
    /// ```
    #[must_use]
    pub fn is_json(&self) -> bool {
        self.essence().eq_ignore_ascii_case("application/json")
    }

    /// Returns whether `other` has the same type and subtype.
    ///
    /// Case and parameters do not matter.
    ///
    /// # Examples
    ///
    /// Comparing two spellings of one type:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::MediaType;
    ///
    /// let a = MediaType::new("audio/midi").unwrap();
    /// let b = MediaType::new("Audio/MIDI; version=1").unwrap();
    /// assert!(a.same_type(&b));
    /// assert_ne!(a, b);
    /// ```
    #[must_use]
    pub fn same_type(&self, other: &Self) -> bool {
        self.essence().eq_ignore_ascii_case(other.essence())
    }

    /// The type and subtype, without parameters and the spaces around them.
    fn essence(&self) -> &str {
        let text = self.as_str();
        text.split_once(';')
            .map_or(text, |(essence, _)| essence)
            .trim()
    }
}

/// A short reason that goes with a reply's status (M2-103 §7.3, Table 14).
///
/// It may take at most 512 bytes after JSON escaping.
///
/// # Examples
///
/// A quote takes two bytes once escaped:
///
/// ```
/// use tutti_midi_ci_pe::header::Message;
///
/// assert!(Message::new(&"a".repeat(512)).is_some());
/// assert!(Message::new(&"\"".repeat(256)).is_some());
/// assert!(Message::new(&"\"".repeat(257)).is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[checked_text(error = TextError, check = |t| if escaped_len(t) > Message::MAX_ESCAPED_LEN {
    Err(TextError::TooLong { max: Message::MAX_ESCAPED_LEN })
} else {
    Ok(())
})]
pub struct Message(String);

impl Message {
    /// The most bytes a message may take after escaping, 512.
    pub const MAX_ESCAPED_LEN: usize = 512;
}

#[cfg(test)]
mod tests {
    use core::fmt;

    use super::*;

    // `tutti_test_support::range_contract::check_range_contract` does not fit these types: it takes a
    // `Copy` value read back by `Into<raw>`, and these are built by a `Result`
    // that says why and leave as `as_str`. `new` is `try_from(..).ok()` by
    // definition, so no test compares the two.

    fn too_long(max: usize) -> Result<(), TextError> {
        Err(TextError::TooLong { max })
    }

    fn refused(error: BoundedTextError) -> Result<(), TextError> {
        Err(TextError::Bounded(error))
    }

    /// A type of 1 to `max` bytes of `a`: exactly `max` is kept, one more is
    /// too long, nothing is empty, and a two-byte character across `max` is
    /// refused for its character (these alphabets are ASCII), never split.
    fn bound<T>(max: usize)
    where
        for<'a> T: TryFrom<&'a str, Error = TextError> + fmt::Debug,
    {
        assert!(T::try_from("a".repeat(max).as_str()).is_ok());
        assert_eq!(
            T::try_from("a".repeat(max + 1).as_str()).map(drop),
            refused(BoundedTextError::TooLong { max })
        );
        // The type's own check (an empty body) or the inline text's.
        assert!(matches!(
            T::try_from("").map(drop),
            Err(TextError::Empty | TextError::Bounded(BoundedTextError::TooShort { min: 1 }))
        ));
        let straddling = format!("{}é", "a".repeat(max - 1));
        assert_eq!(straddling.len(), max + 1);
        assert!(matches!(
            T::try_from(straddling.as_str()),
            Err(TextError::Character { .. })
        ));
    }

    /// M2-103 Table 13, Table 39, Table 16 and M2-111 §2.3: each type's limit
    /// in bytes.
    #[test]
    fn a_byte_bounded_text_holds_exactly_its_limit() {
        bound::<ResourceName>(36);
        bound::<ResourceId>(36);
        bound::<SubscribeId>(8);
        bound::<MediaType>(75);
    }

    /// M2-103 §8.4: the `X-` of a custom Resource counts in the 36, and a name
    /// of the prefix alone has no body.
    #[test]
    fn a_resource_name_refuses_by_its_reason() {
        assert!(ResourceName::new(&format!("X-{}", "a".repeat(34))).is_some());
        assert_eq!(
            ResourceName::try_from(format!("X-{}", "a".repeat(35))).map(drop),
            refused(BoundedTextError::TooLong { max: 36 })
        );
        assert_eq!(
            ResourceName::try_from("X-").map(drop),
            Err(TextError::Empty)
        );
        for bad in [
            "Channel List",
            "Channel_List",
            "Cha-nnel",
            "x-Custom",
            "Channel\u{e9}",
        ] {
            assert_eq!(
                ResourceName::try_from(bad).map(drop),
                Err(TextError::Character {
                    allowed: "ASCII letters and digits"
                }),
                "{bad}"
            );
        }
    }

    /// M2-103 Table 13 and Table 39: the alphabets of an id.
    #[test]
    fn an_id_refuses_a_character_outside_its_alphabet() {
        for bad in ["prog-1", "prog 1", "prog\u{e9}"] {
            assert!(matches!(
                ResourceId::try_from(bad),
                Err(TextError::Character { .. })
            ));
        }
        assert!(ResourceId::new("prog_1").is_some());
        for bad in ["Sub328", "sub-1"] {
            assert!(matches!(
                SubscribeId::try_from(bad),
                Err(TextError::Character { .. })
            ));
        }
        assert!(SubscribeId::new("sub_328").is_some());
        // Printable ASCII is 32 to 126 only.
        for bad in ["\u{1f}", "\u{7f}", "a\0"] {
            assert!(matches!(
                MediaType::try_from(bad),
                Err(TextError::Character { .. })
            ));
        }
        assert!(MediaType::new(" ~").is_some());
    }

    /// M2-103 §6.1, §6.1.4: 1 to 20 bytes with the `x-` prefix among them, and
    /// not all digits.
    /// Spec: m2-103/6.1#1, m2-103/7.1.1#3
    #[test]
    fn a_property_name_refuses_by_its_reason() {
        let text = |e| PropertyNameError::Text(e);
        assert!(PropertyName::new(&"a".repeat(20)).is_some());
        assert_eq!(
            PropertyName::try_from("a".repeat(21)).map(drop),
            Err(text(TextError::Bounded(BoundedTextError::TooLong {
                max: 20
            })))
        );
        assert!(PropertyName::new(&format!("x-{}", "a".repeat(18))).is_some());
        assert_eq!(
            PropertyName::try_from(format!("x-{}", "a".repeat(19))).map(drop),
            Err(text(TextError::Bounded(BoundedTextError::TooLong {
                max: 20
            })))
        );
        let straddling = format!("{}é", "a".repeat(19));
        assert!(matches!(
            PropertyName::try_from(straddling),
            Err(PropertyNameError::Text(TextError::Character { .. }))
        ));
        for other in ["a b", "a_b", "a.b"] {
            assert!(PropertyName::new(other).is_none(), "{other}");
        }
        assert_eq!(
            PropertyName::try_from("").map(drop),
            Err(text(TextError::Empty))
        );
        assert_eq!(
            PropertyName::try_from("x-").map(drop),
            Err(text(TextError::Empty))
        );
        assert_eq!(
            PropertyName::try_from("120").map(drop),
            Err(PropertyNameError::AllDigits)
        );
        assert_eq!(
            PropertyName::try_from("x-12").map(drop),
            Err(PropertyNameError::AllDigits)
        );
        assert!(PropertyName::new("a120").is_some());
        for bad in ["my_key", "my key", "X-key"] {
            assert!(matches!(
                PropertyName::try_from(bad),
                Err(PropertyNameError::Text(TextError::Character { .. }))
            ));
        }
    }

    /// M2-103 Table 14: 512 bytes after escaping. A character that escapes to
    /// six bytes across the bound is refused whole.
    #[test]
    fn a_message_is_bounded_by_its_escaped_bytes() {
        let ok = |t: &str| Message::try_from(t).map(drop);
        assert_eq!(ok(&"a".repeat(512)), Ok(()));
        assert_eq!(ok(&"a".repeat(513)), too_long(512));
        // A quote escapes to two bytes, a BMP character to six, one outside the
        // BMP to twelve.
        assert_eq!(ok(&"\"".repeat(256)), Ok(()));
        assert_eq!(ok(&"\"".repeat(257)), too_long(512));
        assert_eq!(ok(&"\u{1f3b9}".repeat(42)), Ok(()));
        assert_eq!(ok(&"\u{1f3b9}".repeat(43)), too_long(512));
        // 85 notes are 510 escaped bytes: two more bytes fit, a third does not.
        let notes = "\u{266a}".repeat(85);
        assert_eq!(ok(&format!("{notes}aa")), Ok(()));
        assert_eq!(ok(&format!("{notes}aaa")), too_long(512));
        assert_eq!(ok(&format!("{notes}\u{266a}")), too_long(512));
    }

    /// The refusal of the inline text is carried whole, whatever its cause.
    #[test]
    fn a_text_refusal_is_carried_with_its_cause() {
        for refusal in [
            BoundedTextError::TooShort { min: 1 },
            BoundedTextError::TooLong { max: 9 },
            BoundedTextError::Nul,
            BoundedTextError::Bom,
        ] {
            let error = TextError::from(refusal);
            assert_eq!(error, TextError::Bounded(refusal));
            assert_eq!(
                core::error::Error::source(&error).map(ToString::to_string),
                None,
                "transparent: the cause is the message"
            );
            assert_eq!(error.to_string(), refusal.to_string());
        }
    }

    /// M2-103 §6.1.6: the data is JSON when the type and subtype are
    /// `application/json`, whatever the case, the parameters and the spaces round
    /// the semicolon; a parameter that names the type does not make another type
    /// JSON.
    #[test]
    fn json_is_judged_by_type_and_subtype() {
        let is_json = |text: &str| MediaType::new(text).unwrap().is_json();
        for json in [
            "application/json",
            "Application/JSON;charset=UTF-8",
            "application/json; charset=utf-8",
            "application/json ;charset=utf-8",
            "  application/json  ;  a=b; c=d",
        ] {
            assert!(is_json(json), "{json}");
        }
        for other in [
            "application/octet-stream; x=application/json",
            "application/jsonx",
            "text/application/json",
            "x/application/json;a=b",
            ";application/json",
        ] {
            assert!(!is_json(other), "{other}");
        }
        assert_eq!(MediaType::JSON.as_str(), "application/json");
    }

    /// An ordinary mixed-case suffix is accepted by the types that take one.
    #[test]
    fn a_mixed_case_name_is_accepted() {
        assert_eq!(
            PropertyName::new("x-uniqueKey").unwrap().as_str(),
            "x-uniqueKey"
        );
        assert_eq!(
            ResourceName::new("X-MyResource").unwrap().as_str(),
            "X-MyResource"
        );
        assert_eq!(SubscribeId::new("abcdefgh").unwrap().as_str(), "abcdefgh");
    }

    /// M2-103 Table 16: the literal media types are valid media types, and the
    /// one a Resource lists by default is JSON.
    #[test]
    fn the_named_media_types_are_the_ones_new_accepts() {
        assert_eq!(MediaType::JSON, MediaType::new("application/json").unwrap());
        assert_eq!(
            MediaType::OCTET_STREAM,
            MediaType::new("application/octet-stream").unwrap()
        );
    }

    #[cfg(feature = "serde")]
    mod serde_text {
        use super::*;

        /// A type serialises as its bare text and reads back; the text it
        /// refuses is refused at decode.
        fn round_trip<T>(valid: &str, invalid: &str)
        where
            T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + fmt::Debug,
        {
            let json = serde_json::to_string(valid).unwrap();
            let value: T = serde_json::from_str(&json).unwrap();
            assert_eq!(serde_json::to_string(&value).unwrap(), json);
            assert_eq!(value, serde_json::from_str(&json).unwrap());
            assert!(serde_json::from_str::<T>(&serde_json::to_string(invalid).unwrap()).is_err());
        }

        #[test]
        fn the_text_types_round_trip_as_text_and_refuse_a_bad_decode() {
            round_trip::<ResourceName>("X-Custom", "bad name");
            round_trip::<ResourceId>("prog_1", "prog-1");
            round_trip::<SubscribeId>("sub_1", "Sub1");
            round_trip::<PropertyName>("x-key", "12");
            round_trip::<MediaType>("audio/midi", "caf\u{e9}");
        }
    }
}
