use super::*;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{U7, U14};
use tutti_music::PitchClass;
use tutti_units::{Cents, FrequencyRatio, OutOfRange, Semitones};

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

fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

/// The interval of a frequency ratio, 12 semitones to a doubling.
fn interval(ratio: f64) -> Semitones {
    Semitones::from_pitch_ratio(FrequencyRatio::new(ratio).unwrap())
}

/// The pitch of a frequency in semitones above note 0, note 69 at 440 Hz (the format's own
/// reference, section "Frequency Data Format").
fn pitch_of(hz: f64) -> Semitones {
    Semitones::new(69.0) + interval(hz / 440.0)
}

/// Half a step of 100/16384 cents, in semitones.
const HALF_STEP: f64 = 0.5 / 16384.0;

/// Twelve equal steps with A4 at 432 Hz: every key is 432/440 below its number, key 0 below
/// note 0.
///
/// Spec: mts/frequency-data#1
#[test]
fn equal_temperament_on_432_hz_is_refused_whole_or_leaves_key_0() {
    let a432 = |key: NoteNumber| {
        let above = f64::from(key.get()) - 69.0;
        pitch_of(432.0 * Semitones::new(above).to_pitch_ratio())
    };
    let refused = KeyTable::from_pitches(|key| Some(a432(key))).unwrap_err();
    assert_eq!(refused.key, key(0));

    let table = KeyTable::from_pitches(|key| {
        Some(a432(key)).filter(|&pitch| FrequencyData::checked_nearest(pitch).is_some())
    })
    .unwrap();
    assert!(table.get(key(0)).is_no_change());
    let low = interval(432.0 / 440.0).get();
    assert!((low + 0.317667).abs() < 1e-6);
    for number in 1..=127 {
        let got = table.get(key(number)).pitch().unwrap().get();
        let expected = f64::from(number) + low;
        assert!((got - expected).abs() <= HALF_STEP, "key {number}: {got}");
    }
}

/// 5-limit just intonation on middle C: each degree within half a step of its ratio.
///
/// Spec: mts/frequency-data#1
#[test]
fn just_intonation_lands_within_a_word_of_its_ratios() {
    let ratios = [
        (1.0, 1.0),
        (16.0, 15.0),
        (9.0, 8.0),
        (6.0, 5.0),
        (5.0, 4.0),
        (4.0, 3.0),
        (45.0, 32.0),
        (3.0, 2.0),
        (8.0, 5.0),
        (5.0, 3.0),
        (9.0, 5.0),
        (15.0, 8.0),
    ];
    let just = |number: u8| {
        let (over, under) = ratios[usize::from(number % 12)];
        f64::from(number / 12 * 12) + interval(over / under).get()
    };
    let table = KeyTable::from_pitches(|key| Some(Semitones::new(just(key.get())))).unwrap();
    for number in 0..=127 {
        let got = table.get(key(number)).pitch().unwrap().get();
        assert!((got - just(number)).abs() <= HALF_STEP, "key {number}");
    }
    // The fifth over middle C is 701.955 cents, not equal temperament's 700.
    let fifth = table.get(key(67)).pitch().unwrap().get() - 60.0;
    assert!((fifth - 7.01955).abs() < 1e-4, "{fifth}");
}

#[test]
fn an_unmapped_key_is_no_change() {
    let mut asked = Vec::new();
    let table = KeyTable::from_pitches(|key| {
        asked.push(key.get());
        (key.get() % 2 == 0).then(|| Semitones::new(f64::from(key.get())))
    })
    .unwrap();
    assert_eq!(asked, (0..=127).collect::<Vec<u8>>());
    for number in 0..=127 {
        let expected = if number % 2 == 0 {
            FrequencyData::equal_tempered(key(number))
        } else {
            FrequencyData::NO_CHANGE
        };
        assert_eq!(table.get(key(number)), expected, "key {number}");
    }
}

/// The words run from note 0 to `7F 7F 7E`, one step of 1/16384 semitone below note 128;
/// `7F 7F 7F`, the next step, means no change and names no frequency.
///
/// Spec: mts/frequency-data#2
#[test]
fn a_pitch_no_word_names_is_refused_with_its_key() {
    let top = 128.0 - 2.0 / 16384.0;
    let at = |pitch: f64| {
        KeyTable::from_pitches(|number| (number.get() == 60).then(|| Semitones::new(pitch)))
            .map(|table| table.get(key(60)))
    };
    assert_eq!(at(0.0), Ok(FrequencyData::new(0).unwrap()));
    assert_eq!(at(-0.4 / 16384.0), Ok(FrequencyData::new(0).unwrap()));
    assert_eq!(at(top), Ok(FrequencyData::TOP));
    assert_eq!(at(top + 0.4 / 16384.0), Ok(FrequencyData::TOP));
    for bad in [-1.0 / 16384.0, top + 1.0 / 16384.0, 128.0, f64::INFINITY] {
        assert_eq!(
            at(bad),
            Err(PitchOutOfRange {
                key: key(60),
                pitch: Semitones::new(bad)
            }),
            "{bad}"
        );
    }
    assert_eq!(at(f64::NAN).unwrap_err().key, key(60));
}

/// Spec: mts/frequency-data#2
#[test]
fn a_checked_word_is_none_where_no_word_names_the_pitch() {
    let at = |steps: f64| {
        FrequencyData::checked_nearest(Semitones::new(steps / 16384.0)).map(FrequencyData::get)
    };
    // `7F 7F 7E` is the last word that names a frequency; one more is "no change".
    let top = 128.0 * 16384.0 - 2.0;
    assert_eq!(at(0.0), Some(0));
    assert_eq!(at(-0.4), Some(0));
    assert_eq!(at(-0.5), None);
    assert_eq!(at(0.5), Some(1));
    assert_eq!(at(top), Some(0x1F_FFFE));
    assert_eq!(at(top + 0.4), Some(0x1F_FFFE));
    assert_eq!(at(top + 0.5), None);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(at(bad), None, "{bad}");
    }
}

/// A tuning program is written by a MIDI Tuning Standard message (System Exclusive), by a Data
/// Entry, Increment or Decrement of MIDI 1.0 (CC 6, 38, 96, 97), whatever RPN is selected, and
/// chosen by RPN 3 and 4 (MIDI Tuning, Tuning Program and Bank Select). No other RPN of MIDI
/// 2.0 and no other message uses one.
#[test]
fn what_may_use_a_tuning_program() {
    use tutti_midi1::control_change::ControllerNumber;
    use tutti_midi1::parameter_number::Rpn;
    use tutti_midi1::{MidiChannel, U7, channel_voice};
    use tutti_ump::midi2::{ChannelVoice, ControlValue};
    use tutti_ump::{Message, Ump};

    let change = |number| {
        let number = ControllerNumber::new(number).unwrap();
        let change = channel_voice::Message::control_change(number, U7::MIN);
        Ump::from(Message::midi1(MidiChannel::MIN, change))
    };
    let registered = |controller| {
        let message = ChannelVoice::RegisteredController {
            controller,
            value: ControlValue::MIN,
        };
        Ump::from(Message::midi2(MidiChannel::MIN, message))
    };
    for number in 0..128 {
        let uses = matches!(number, 6 | 38 | 96 | 97);
        assert_eq!(super::may_use_program(change(number)), uses, "CC {number}");
    }
    assert!(super::may_use_program(registered(
        Rpn::TUNING_PROGRAM_SELECT
    )));
    assert!(super::may_use_program(registered(Rpn::TUNING_BANK_SELECT)));
    assert!(!super::may_use_program(registered(
        Rpn::PITCH_BEND_SENSITIVITY
    )));
    // One System Exclusive packet of no data.
    assert!(super::may_use_program(Ump::masked([0x3000_0000, 0, 0, 0])));
}
