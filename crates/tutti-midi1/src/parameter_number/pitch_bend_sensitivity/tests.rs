use super::*;
use crate::parameter_number::DataEntry;

fn cents(raw: u8) -> Cents {
    Cents::new(raw).unwrap()
}

fn data(semitones: u8, cents: u8) -> DataEntry {
    DataEntry::new(U7::new(semitones).unwrap(), U7::new(cents).unwrap())
}

/// **RPN #00/00's data is whole semitones then cents** (M2-104 section 7.4.7.1,
/// M2-115 section 4.1): the MSB is the 100-Cent Units and the LSB the cents, so 2
/// semitones 50 cents is 2.5 semitones.
/// Spec: m2-104/7.4.7.1#1, m2-115/4.1#1, m1/p.18#1
#[test]
fn channel_data_is_semitones_and_cents() {
    let data = data(2, 50);
    let sens = PitchBendSensitivity::try_from(data).unwrap();
    assert_eq!(sens.range().get(), 2.5);
    assert_eq!(sens.cents(), cents(50));
    assert_eq!(sens.to_data_entry(), data);
}

/// Every (semitones, cents) pair with cents below 100 is a range and writes back as read.
/// Spec: m2-104/7.4.7.1#1
#[test]
fn channel_data_round_trips_every_cent() {
    for semitones in 0..=127 {
        for cents in 0..100 {
            let data = data(semitones, cents);
            let sens = PitchBendSensitivity::try_from(data).unwrap();
            assert_eq!(sens.to_data_entry(), data, "{semitones} st {cents} c");
            assert_eq!(
                sens.range().get(),
                f64::from(semitones) + f64::from(cents) / 100.0
            );
        }
    }
}

/// The data carries cents, 0 to 99, under whole semitones, 0 to 127 (M2-104 section 7.4.7.1):
/// the nearest range rounds to the cent, carries into the semitones and stops at both ends.
/// Spec: m2-104/7.4.7.1#1
#[test]
fn the_nearest_range_is_to_the_cent_within_the_data() {
    for (range, semitones, cents) in [
        (2.0, 2, 0),
        (2.504, 2, 50),
        (2.506, 2, 51),
        (2.996, 3, 0),
        (-1.0, 0, 0),
        (127.99, 127, 99),
        (200.0, 127, 99),
        (f64::NAN, 0, 0),
    ] {
        let nearest = PitchBendSensitivity::nearest(Semitones::new(range));
        assert_eq!(nearest.to_data_entry(), data(semitones, cents), "{range}");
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
        assert_eq!(sens.to_data_entry(), data(s, 0), "{s} semitones");
        assert_eq!(sens.range().get(), f64::from(s), "{s} semitones");
    }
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
