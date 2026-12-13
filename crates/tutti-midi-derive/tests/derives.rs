//! The three derives on real types: what they write is what their docs say.

use tutti_midi_derive::{CheckedText, TextEnum, WireEnum};
use tutti_units::OutOfRange;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
enum Sign {
    #[wire(0x7F)]
    Negative,
    #[wire(0)]
    Positive,
    #[wire(5)]
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
#[wire_enum(repr = u16)]
enum Wide {
    #[wire(1)]
    Low,
    #[wire(0x0101)]
    High,
}

/// A wire value reads back as its variant and every variant writes its value, in declaration
/// order for `ALL`; a value no variant has is refused with the defined ones listed.
#[test]
fn a_wire_enum_round_trips_each_variant_and_refuses_the_rest() {
    assert_eq!(
        Sign::ALL.map(Sign::get),
        [0x7F, 0, 5],
        "ALL is in declaration order"
    );
    for sign in Sign::ALL {
        assert_eq!(Sign::new(sign.get()), Some(sign));
        assert_eq!(Sign::try_from(u8::from(sign)), Ok(sign));
    }
    assert_eq!(Sign::new(6), None);
    let OutOfRange(raw) = Sign::try_from(6).unwrap_err();
    assert_eq!(raw, 6);
    assert_eq!(Wide::new(0x0101), Some(Wide::High));
    assert_eq!(u16::from(Wide::Low), 1);
    assert_eq!(Wide::new(2), None);
}

/// The refusal says which values are defined, sorted.
#[test]
fn a_wire_enum_error_lists_the_defined_values() {
    let text = Sign::try_from(6).unwrap_err().to_string();
    assert!(text.contains("0x00, 0x05, 0x7f"), "{text}");
}

#[derive(Debug, PartialEq, Eq)]
struct UnlistedText {
    allowed: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
#[text_enum(error = UnlistedText)]
enum Kind {
    #[text("cc")]
    ControlChange,
    #[text("chPress")]
    ChannelPressure,
}

/// A text reads back as its variant; any other lists every text in declaration order.
#[test]
fn a_text_enum_round_trips_and_lists_its_texts() {
    for kind in [Kind::ControlChange, Kind::ChannelPressure] {
        assert_eq!(Kind::new(kind.as_str()), Some(kind));
    }
    assert!(Kind::try_from("pb").is_err());
    assert_eq!(
        Kind::try_from("pb").err(),
        Some(UnlistedText {
            allowed: &["cc", "chPress"]
        })
    );
}

#[derive(Debug, PartialEq, Eq)]
enum NameError {
    NotAscii,
    TooLong,
}

#[derive(Debug, PartialEq, Eq)]
struct Short(String);

impl AsRef<str> for Short {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::str::FromStr for Short {
    type Err = NameError;

    fn from_str(text: &str) -> Result<Self, NameError> {
        if text.len() <= 4 {
            Ok(Self(text.to_owned()))
        } else {
            Err(NameError::TooLong)
        }
    }
}

/// Named as the generated parameter is: the check must still be this fn.
fn text(text: &str) -> Result<(), NameError> {
    if text.is_ascii() {
        Ok(())
    } else {
        Err(NameError::NotAscii)
    }
}

#[derive(CheckedText)]
#[checked_text(error = NameError, check = text)]
struct Name(Short);

/// The check runs before the store: a text that fails both is refused by the check, and the
/// derive's `check` argument may name a fn called `text`, as the generated code has no local of
/// that name in scope.
#[test]
fn a_checked_text_checks_before_it_stores() {
    assert_eq!(Name::new("abc").map(|n| n.to_string()), Some("abc".into()));
    assert_eq!(
        Name::try_from("caf\u{e9}!").err(),
        Some(NameError::NotAscii)
    );
    assert_eq!(Name::try_from("abcdef").err(), Some(NameError::TooLong));
    assert_eq!(String::from(Name::try_from("ok").unwrap()), "ok");
}
