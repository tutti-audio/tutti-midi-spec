//! The three derives on real types: what they write is what their docs say.

// `CheckedText` names `::alloc`.
extern crate alloc;

use tutti_midi_derive::{CheckedText, TextEnum, WireEnum};
use tutti_test_support::range_contract::{RangeContract, check_range_contract};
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

/// The derived `new`, `get`, `TryFrom` and `From` keep the range contract: each defined value
/// round-trips and every other raw is refused with an error that carries it.
#[test]
fn a_wire_enum_keeps_the_range_contract() {
    check_range_contract(&RangeContract {
        new: Sign::new,
        get: Sign::get,
        valid: &[0, 5, 0x7F],
        invalid: &[1, 6, 0x7E, 0x80, 255],
    });
    check_range_contract(&RangeContract {
        new: Wide::new,
        get: Wide::get,
        valid: &[1, 0x0101],
        invalid: &[0, 2, 0x0100, 0x0102, u16::MAX],
    });
}

/// A `u16` repr lists its values in four hex digits.
#[test]
fn a_u16_wire_enum_error_lists_four_hex_digits() {
    let text = Wide::try_from(2).unwrap_err().to_string();
    assert!(text.contains("0x0001, 0x0101"), "{text}");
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
    assert_eq!(Kind::ALL, [Kind::ControlChange, Kind::ChannelPressure]);
    for kind in Kind::ALL {
        assert_eq!(Kind::new(kind.as_str()), Some(kind));
    }
    assert_eq!(Kind::ControlChange.as_str(), "cc");
    assert_eq!(Kind::new("pb"), None);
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

#[derive(CheckedText)]
#[checked_text(error = NameError, check = |t| if t.is_empty() { Err(NameError::NotAscii) } else { Ok(()) })]
struct NonEmpty(Short);

/// A closure is a check as a fn path is, and the derived `as_str` and `Display` read the store.
#[test]
fn a_checked_text_check_may_be_a_closure() {
    assert_eq!(NonEmpty::try_from("").err(), Some(NameError::NotAscii));
    let name = NonEmpty::try_from("ab").unwrap();
    assert_eq!((name.as_str(), name.to_string()), ("ab", "ab".to_owned()));
    assert_eq!(
        NonEmpty::try_from(String::from("abcde")).err(),
        Some(NameError::TooLong)
    );
}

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

/// The derived conversions give the text back: `TryFrom<String>` checks as `new` does and
/// `From<Name> for String` returns the stored text.
#[test]
fn a_checked_text_converts_to_and_from_string() {
    let name = Name::try_from(String::from("abc")).unwrap();
    assert_eq!(String::from(name), "abc");
    assert_eq!(
        Name::try_from(String::from("caf\u{e9}")).err(),
        Some(NameError::NotAscii)
    );
}

/// A text no variant has is `None` from `new` and an error that lists every text, and each
/// variant's text reads back as that variant.
#[test]
fn a_text_enum_reads_each_text_back_as_its_variant() {
    for (text, kind) in [
        ("cc", Kind::ControlChange),
        ("chPress", Kind::ChannelPressure),
    ] {
        assert_eq!(Kind::new(text), Some(kind));
        assert_eq!(Kind::try_from(text), Ok(kind));
        assert_eq!(kind.as_str(), text);
    }
    assert_eq!(Kind::new("CC"), None);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
enum Mode {
    #[text("on")]
    On,
    #[text("off")]
    Off,
}

/// The derive writes the refusal, and `Display` and `FromStr` agree with `as_str` and `new`.
#[test]
fn a_text_enum_without_an_error_attribute_writes_its_own_refusal_and_string_impls() {
    assert_eq!(Mode::On.to_string(), "on");
    assert_eq!("off".parse::<Mode>(), Ok(Mode::Off));
    let refused = "dim".parse::<Mode>().unwrap_err();
    assert_eq!(
        refused,
        ModeError {
            allowed: &["on", "off"]
        }
    );
    assert_eq!(refused.to_string(), "not one of on, off");
    assert_eq!(Mode::try_from("dim"), Err(refused));
}
