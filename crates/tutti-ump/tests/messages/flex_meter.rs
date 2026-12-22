//! Flex Set Tempo, Set Time Signature and Set Metronome as unit values (M2-104 sections
//! 7.5.3 and 7.5.4).

use tutti_music::TimeSignature;
use tutti_ump::flex::SetTimeSignature as Wire;
use tutti_ump::flex::{
    BarAccents, NoMeterError, NoWholeClocksError, SetMetronome, SetTempo, WholeNoteDenominatorError,
};
use tutti_units::Bpm;

fn time_signature(beats: u32, value: u32) -> TimeSignature {
    TimeSignature::from_numbers(beats, value).unwrap()
}

fn bpm_of(bpm: f64) -> Bpm {
    Bpm::new(bpm).unwrap()
}

fn wire(numerator: u8, denominator: u8) -> Wire {
    Wire {
        numerator,
        denominator,
        number_of_32nd_notes: 8,
    }
}

/// Section 7.5.3: the field is 10 ns units per quarter note, so 120 bpm (0.5 s)
/// is 50,000,000 and 60 bpm (one second a quarter) is 100,000,000.
/// Spec: m2-104/msg/d/00.00
#[test]
fn a_tempo_is_ten_ns_units_per_quarter() {
    assert_eq!(SetTempo::new(50_000_000).bpm(), Bpm::new(120.0));
    assert_eq!(SetTempo::new(100_000_000).bpm(), Bpm::new(60.0));
}

/// The slowest the field holds is 1.39698 bpm (section 7.5.3); a field of 0 is
/// no tempo; the fastest, 1, is 6e9 bpm.
#[test]
fn the_field_has_a_slowest_tempo_and_zero_is_none() {
    let slowest = SetTempo::new(u32::MAX).bpm().unwrap().get();
    assert!((slowest - 1.39698).abs() < 1e-4, "{slowest}");
    assert_eq!(SetTempo::new(0).bpm(), None);
    assert_eq!(SetTempo::new(1).bpm(), Bpm::new(6.0e9));
}

/// Section 7.5.4: the denominator is a negative power of 2 (2 is a
/// quarter note, 3 an eighth note).
/// Spec: m2-104/msg/d/00.01
#[test]
fn the_denominator_is_a_power_of_two_exponent() {
    assert_eq!(
        TimeSignature::try_from(wire(4, 2)),
        Ok(time_signature(4, 4))
    );
    assert_eq!(
        TimeSignature::try_from(wire(7, 3)),
        Ok(time_signature(7, 8))
    );
    assert_eq!(
        TimeSignature::try_from(wire(3, 1)),
        Ok(time_signature(3, 2))
    );
    assert_eq!(
        TimeSignature::try_from(wire(6, 6)),
        Ok(time_signature(6, 64))
    );
}

/// What the meter cannot hold is refused, never clamped: a zero denominator is
/// non-standard (7.5.4), a numerator of 0 is outside 1 to 256, and the meter's
/// own ceilings (64 beats, a 64th note) apply.
#[test]
fn what_the_meter_cannot_hold_is_refused() {
    for (n, d) in [(4, 0), (0, 2), (65, 2), (4, 7), (4, 31), (4, 32), (4, 255)] {
        assert_eq!(
            TimeSignature::try_from(wire(n, d)),
            Err(NoMeterError(wire(n, d))),
            "{n}/{d}"
        );
    }
    assert_eq!(
        TimeSignature::try_from(wire(64, 2)),
        Ok(time_signature(64, 4))
    );
}

/// Section 7.5.3: the field written for a tempo is its beat period in 10 ns units, 120 bpm
/// 50,000,000 and 60 bpm 100,000,000, and `SetTempo::bpm` reads it back; the
/// slowest and fastest the field holds are its two ends, and a tempo past either end has no
/// field.
#[test]
fn a_tempo_writes_its_ten_ns_units_per_quarter() {
    let field = |bpm| SetTempo::from_bpm(bpm_of(bpm)).map(SetTempo::get);
    assert_eq!(field(120.0), Some(50_000_000));
    assert_eq!(field(60.0), Some(100_000_000));
    assert_eq!(field(6.0e9), Some(1));
    // 60 / 4294967295 s per quarter is the slowest tempo the field holds.
    assert_eq!(field(60.0e8 / f64::from(u32::MAX)), Some(u32::MAX));
    assert_eq!(field(1.0), None);
    assert_eq!(field(1.0e12), None);
    for bpm in [20.0, 93.7, 128.0, 300.0] {
        let bpm = bpm_of(bpm);
        let back = SetTempo::from_bpm(bpm).unwrap().bpm().unwrap().get();
        assert!((back - bpm.get()).abs() < 1e-6, "{bpm:?} -> {back}");
        // The tempo read back writes the same field: within one field step.
        assert_eq!(SetTempo::from_bpm(bpm_of(back)), SetTempo::from_bpm(bpm));
    }
}

/// **The tempo field is read at the resolution of one 10 ns unit.** Section
/// 7.5.3 leaves a sequencer to choose how many bits of the field it supports;
/// this one supports all 32. The field is 10 ns units per quarter note, so a
/// quarter of 5 s (500,000,000 units) is 60 / 5 = 12 bpm, 1 s (100,000,000) is
/// 60 bpm, 0.5 s (50,000,000) is 120 bpm and one unit (10 ns) is
/// 60 / 10e-9 = 6e9 bpm; and a field one unit above any of them is a slower
/// tempo, so no low bit of the field is discarded.
/// Spec: m2-104/7.5.3#7, m2-116/7.1.1#5
#[test]
fn the_tempo_field_is_read_to_the_unit() {
    for (field, bpm) in [
        (500_000_000u32, 12.0),
        (100_000_000, 60.0),
        (50_000_000, 120.0),
        (1, 6.0e9),
    ] {
        assert_eq!(SetTempo::new(field).bpm(), Bpm::new(bpm), "{field}");
        let slower = SetTempo::new(field + 1).bpm().unwrap().get();
        assert!(slower < bpm, "{field}: {slower}");
    }
}

/// Section 7.5.4: 7/8 writes as numerator 7, denominator exponent 3 (an eighth
/// note) and 8 thirty-seconds in 24 clocks; every signature but a whole-note
/// denominator reads back as itself.
/// Spec: m2-104/msg/d/00.01
#[test]
fn a_time_signature_writes_its_numerator_and_exponent() {
    let wire = Wire::try_from(time_signature(7, 8)).unwrap();
    assert_eq!(
        (wire.numerator, wire.denominator, wire.number_of_32nd_notes),
        (7, 3, 8)
    );
    for beats in 1..=64 {
        for exponent in 1..=6 {
            let signature = time_signature(beats, 1 << exponent);
            let wire = Wire::try_from(signature).unwrap();
            assert_eq!(u32::from(wire.numerator), beats);
            assert_eq!(u32::from(wire.denominator), exponent);
            assert_eq!(TimeSignature::try_from(wire), Ok(signature));
        }
    }
    // A whole-note denominator would be exponent 0, non-standard: no message.
    assert_eq!(
        Wire::try_from(time_signature(4, 1)),
        Err(WholeNoteDenominatorError(time_signature(4, 1)))
    );
}

/// A Standard MIDI File tempo (microseconds per quarter) is 100 units each; `0` declares no tempo
/// and a period past the 32-bit field has no field, neither clamped.
#[test]
fn a_midi_file_tempo_is_a_hundred_units_per_microsecond_and_is_refused_out_of_range() {
    let field = |micros| SetTempo::from_micros_per_quarter(micros).map(SetTempo::get);
    assert_eq!(field(500_000), Some(50_000_000));
    assert_eq!(field(1), Some(100));
    assert_eq!(field(u32::MAX / 100), Some(u32::MAX / 100 * 100));
    assert_eq!(field(u32::MAX / 100 + 1), None);
    assert_eq!(field(0), None);
}

/// Section 7.5.5: a click on every beat is `4 * 24 / note value` clocks (a quarter 24, an
/// eighth 12, a half 48, a whole 96); the bar is undivided, its beat count in Part 1 and
/// Parts 2 and 3 zero, so the parts add up to the bar's beats; a 64th note's beat (1.5
/// clocks) has no integer field.
/// Spec: m2-104/7.5.5#5, m2-104/7.5.5#9
#[test]
fn a_metronome_clicks_each_beat_with_an_undivided_bar() {
    for (beats, value, clocks) in [(4, 4, 24), (6, 8, 12), (3, 2, 48), (1, 1, 96), (5, 16, 6)] {
        let m = SetMetronome::try_from(time_signature(beats, value)).unwrap();
        assert_eq!(u32::from(m.clocks_per_click), clocks, "{beats}/{value}");
        assert_eq!(m.accents.parts(), [beats as u8, 0, 0]);
        assert!(matches!(m.accents, BarAccents::Undivided(_)));
        assert_eq!(u32::from(m.accents.beats()), beats);
        assert_eq!((m.subdivision_clicks_1, m.subdivision_clicks_2), (0, 0));
    }
    assert_eq!(
        SetMetronome::try_from(time_signature(4, 64)),
        Err(NoWholeClocksError(time_signature(4, 64)))
    );
}
