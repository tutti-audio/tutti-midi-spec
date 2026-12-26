//! The limits of the text types of the standard Resources, in characters or bytes.

use tutti_midi_ci_pe::header;
use tutti_midi_ci_pe::property;
use tutti_midi_ci_pe::resource::links::CustomRole;
use tutti_midi_ci_pe::resource::mode_list::ModeId;
use tutti_midi_ci_pe::resource::state::StateId;
use tutti_ump::unicode::BoundedTextError;

/// M2-106 §2.2 and M2-103 Table 64: the limit counts characters, so a
/// multibyte character is one and the bytes kept can pass the count.
#[test]
fn a_character_bounded_text_counts_characters() {
    fn chars<T>(max: usize)
    where
        for<'a> T: TryFrom<&'a str, Error = header::TextError> + std::fmt::Debug,
    {
        assert!(T::try_from("é".repeat(max).as_str()).is_ok());
        assert_eq!(
            T::try_from("é".repeat(max + 1).as_str()).map(drop),
            Err(header::TextError::TooManyChars { max })
        );
        assert_eq!(T::try_from("").map(drop), Err(header::TextError::Empty));
    }
    chars::<ModeId>(36);
    // A manufacturer's role counts its `x-` in the 32 (M2-103 §13).
    let role = |n: usize| format!("x-{}", "é".repeat(n));
    assert!(CustomRole::try_from(role(30).as_str()).is_ok());
    assert_eq!(
        CustomRole::try_from(role(31).as_str()).map(drop),
        Err(header::TextError::TooManyChars { max: 32 })
    );
}

/// M2-103 §8.3: a required string is not empty, and has no bound.
#[test]
fn a_required_text_is_refused_only_when_empty() {
    assert_eq!(
        property::Text::try_from("").map(drop),
        Err(header::TextError::Empty)
    );
    assert_eq!(
        property::Text::new(&"é".repeat(10_000))
            .unwrap()
            .as_str()
            .len(),
        20_000
    );
}

/// M2-111 §2.3: a State Id is 1 to 36 bytes of ASCII letters, digits and `_`; a two-byte
/// character across the limit is refused for its character, never split.
#[test]
fn a_state_id_is_at_most_36_bytes_of_ascii_letters_digits_and_underscore() {
    assert!(StateId::try_from("a".repeat(36).as_str()).is_ok());
    assert_eq!(
        StateId::try_from("a".repeat(37).as_str()).map(drop),
        Err(header::TextError::Bounded(BoundedTextError::TooLong {
            max: 36
        }))
    );
    assert!(matches!(
        StateId::try_from("").map(drop),
        Err(header::TextError::Empty
            | header::TextError::Bounded(BoundedTextError::TooShort { min: 1 }))
    ));
    let straddling = format!("{}é", "a".repeat(35));
    assert!(matches!(
        StateId::try_from(straddling.as_str()),
        Err(header::TextError::Character { .. })
    ));
    for bad in ["prog-1", "prog 1", "prog\u{e9}"] {
        assert!(matches!(
            StateId::try_from(bad),
            Err(header::TextError::Character { .. })
        ));
    }
}

#[cfg(feature = "serde")]
#[test]
fn the_resource_text_types_round_trip_as_text_and_refuse_a_bad_decode() {
    fn round_trip<T>(valid: &str, invalid: &str)
    where
        T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
    {
        let json = serde_json::to_string(valid).unwrap();
        let value: T = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&value).unwrap(), json);
        assert_eq!(value, serde_json::from_str(&json).unwrap());
        assert!(serde_json::from_str::<T>(&serde_json::to_string(invalid).unwrap()).is_err());
    }
    round_trip::<StateId>("fullState", "full state");
    round_trip::<ModeId>("mode é", "");
    round_trip::<CustomRole>("x-role", "role");
    round_trip::<property::Text>("title", "");
}
