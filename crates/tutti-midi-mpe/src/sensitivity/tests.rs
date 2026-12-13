use super::*;

fn cents(raw: u8) -> BendCents {
    BendCents::new(raw).unwrap()
}

fn data(semitones: u8, cents: u8) -> RegisteredData {
    RegisteredData::new(U7::new(semitones).unwrap(), U7::new(cents).unwrap())
}

/// **RPN #00/00's data is whole semitones then cents** (M2-104 section 7.4.7.1,
/// M2-115 section 4.1): the MSB is the Hundred-Cent Units and the LSB the cents, so 2
/// semitones 50 cents is 2.5 semitones, and the word is the two fields in its top 14 bits.
/// Spec: m2-104/7.4.7.1#1, m2-115/4.1#1
#[test]
fn channel_data_is_semitones_and_cents() {
    let data = data(2, 50);
    assert_eq!(data.to_word(), 2 << 25 | 50 << 18);
    let sens = PitchBendSensitivity::try_from(data).unwrap();
    assert_eq!(sens.semitones().get(), 2.5);
    assert_eq!(sens.whole_semitones().get(), 2);
    assert_eq!(sens.cents(), cents(50));
    assert_eq!(sens.to_channel_data(), data);
    // The 18 bits below the two fields are ignored.
    assert_eq!(RegisteredData::from_word(data.to_word() | 0x3_FFFF), data);
}

/// Every (semitones, cents) pair with cents below 100 is a range and writes back as read.
/// Spec: m2-104/7.4.7.1#1
#[test]
fn channel_data_round_trips_every_cent() {
    for semitones in 0..=127 {
        for cents in 0..100 {
            let data = data(semitones, cents);
            let sens = PitchBendSensitivity::try_from(data).unwrap();
            assert_eq!(sens.to_channel_data(), data, "{semitones} st {cents} c");
            assert_eq!(
                sens.semitones().get(),
                f64::from(semitones) + f64::from(cents) / 100.0
            );
        }
    }
}

/// A cents field of 100 or more is no cents: the data is refused with the field.
#[test]
fn a_cents_field_of_100_or_more_is_refused() {
    for cents in [100, 101, 127] {
        let refused = PitchBendSensitivity::try_from(data(48, cents)).unwrap_err();
        assert_eq!(refused.0, cents);
    }
}

/// A whole-semitone range writes no cents.
#[test]
fn a_whole_semitone_range_is_its_semitones_and_no_cents() {
    for s in 0..=U7::MAX.get() {
        let sens = PitchBendSensitivity::from_semitones(U7::new(s).unwrap());
        assert_eq!(sens.to_channel_data(), data(s, 0), "{s} semitones");
        assert_eq!(sens.semitones().get(), f64::from(s), "{s} semitones");
    }
}

/// The MPE defaults of M1-100 section 2.2.5: 2 semitones for a Manager, 48 for a Member.
#[test]
fn the_mpe_defaults_are_2_and_48_semitones() {
    assert_eq!(
        PitchBendSensitivity::MPE_MANAGER_DEFAULT.to_channel_data(),
        data(2, 0)
    );
    assert_eq!(
        PitchBendSensitivity::MPE_MEMBER_DEFAULT.to_channel_data(),
        data(48, 0)
    );
}

#[cfg(feature = "serde")]
#[test]
fn serde_carries_the_semitones_and_cents_and_checks_the_cents() {
    let sens = PitchBendSensitivity::new(U7::new(2).unwrap(), cents(50));
    let json = serde_json::to_string(&sens).unwrap();
    assert_eq!(json, r#"{"semitones":2,"cents":50}"#);
    assert_eq!(
        serde_json::from_str::<PitchBendSensitivity>(&json).unwrap(),
        sens
    );
    assert!(
        serde_json::from_str::<PitchBendSensitivity>(r#"{"semitones":2,"cents":100}"#).is_err()
    );
    assert!(
        serde_json::from_str::<PitchBendSensitivity>(r#"{"semitones":128,"cents":0}"#).is_err()
    );
}
