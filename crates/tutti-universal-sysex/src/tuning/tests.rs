use super::*;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{U7, U14};
use tutti_music::PitchClass;
use tutti_units::{Cents, OutOfRange, Semitones};

/// The spec's examples of frequency data: `3C 00 00` is middle C, note 60,
/// `45 00 00` is A440, `44 7F 7F` is 439.9984 Hz (one step under it).
///
/// Spec: mts/frequency-data#1
#[test]
fn a_word_is_a_pitch_in_sixteen_thousandths_of_a_semitone() {
    let a = FrequencyData::from_parts(U7::new(0x45).unwrap(), U14::new(0).unwrap());
    assert_eq!(a.pitch(), Some(Semitones::new(69.0)));
    let under = FrequencyData::from_parts(U7::new(0x44).unwrap(), U14::new(0x3FFF).unwrap());
    assert_eq!(under.get() + 1, a.get());
    let step = a.pitch().unwrap().get() - under.pitch().unwrap().get();
    // 100 cents over 2^14 steps: 0.0061 cents.
    assert!((step * 100.0 - 100.0 / 16384.0).abs() < 1e-4, "{step}");
}

/// `7F 7F 7F` is no change and has no pitch; `7F 7F 7E` is the top.
///
/// Spec: mts/frequency-data#2
#[test]
fn no_change_has_no_pitch() {
    assert!(FrequencyData::NO_CHANGE.pitch().is_none());
    assert!(FrequencyData::TOP.pitch().is_some());
    assert_eq!(FrequencyData::NO_CHANGE.semitone(), U7::new(0x7F).unwrap());
    assert_eq!(FrequencyData::NO_CHANGE.fraction(), U14::MAX);
}

/// A no-change word stored in a table leaves the key as it was.
///
/// Spec: mts/frequency-data#3
#[test]
fn setting_no_change_keeps_the_stored_word() {
    let mut table = KeyTable::equal_temperament();
    let key = NoteNumber::new(61).unwrap();
    table.set(key, FrequencyData::NO_CHANGE);
    assert_eq!(table.get(key), FrequencyData::equal_tempered(key));
    table.set(key, FrequencyData::new(0x10_0001).unwrap());
    assert_eq!(table.get(key).get(), 0x10_0001);
}

/// Only `7F 7F 7F` is reserved, so a pitch above the range is sent as `7F 7F 7E` and never
/// as the reserved word; below the range and for a NaN it is note 0.
///
/// Spec: mts/frequency-data#4
#[test]
fn nearest_saturates_and_never_says_no_change() {
    assert_eq!(
        FrequencyData::nearest(Semitones::new(1000.0)),
        FrequencyData::TOP
    );
    assert_eq!(FrequencyData::TOP.get() + 1, FrequencyData::NO_CHANGE.get());
    assert_eq!(FrequencyData::nearest(Semitones::new(-3.0)).get(), 0);
    assert_eq!(FrequencyData::nearest(Semitones::new(f64::NAN)).get(), 0);
    assert_eq!(
        FrequencyData::nearest(Semitones::new(69.0)),
        FrequencyData::equal_tempered(NoteNumber::new(69).unwrap())
    );
}

/// The range contract: 21 bits.
///
/// Spec: mts/frequency-data#5
#[test]
fn a_raw_above_21_bits_is_refused() {
    assert!(FrequencyData::new(0x1F_FFFF).is_some());
    assert!(FrequencyData::new(0x20_0000).is_none());
    assert_eq!(
        FrequencyData::try_from(0x20_0000),
        Err(OutOfRange::<FrequencyData>(0x20_0000))
    );
    assert_eq!(u32::from(FrequencyData::new(5).unwrap()), 5);
}

/// CA-021: 1 byte `00` is -64 cents, `40` is 0, `7F` is +63; 2 byte `00 00`
/// is -100, `40 00` is 0, `7F 7F` is about +100 (8191 steps of 0.012207).
///
/// Spec: ca-021#1
#[test]
fn octave_offsets_follow_the_stated_scales() {
    let one = Offsets::<U7>(
        [0, 0x40, 0x7F, 0, 0, 0, 0, 0, 0, 0, 0, 0].map(|byte| U7::new(byte).unwrap()),
    );
    assert_eq!(one.offset(PitchClass::C), Cents::new(-64.0));
    assert_eq!(one.offset(PitchClass::CSharp), Cents::ZERO);
    assert_eq!(one.offset(PitchClass::D), Cents::new(63.0));
    let two = Offsets::<U14>(
        [0, 0x2000, 0x3FFF, 0, 0, 0, 0, 0, 0, 0, 0, 0].map(|word| U14::new(word).unwrap()),
    );
    assert_eq!(two.offset(PitchClass::C), Cents::new(-100.0));
    assert_eq!(two.offset(PitchClass::CSharp), Cents::ZERO);
    assert!((two.offset(PitchClass::D).get() - 8191.0 * 0.012207).abs() < 1e-2);
}
