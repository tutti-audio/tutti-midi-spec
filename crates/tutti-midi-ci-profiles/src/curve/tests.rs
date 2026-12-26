use tutti_ump::midi2::ControlValue;

use super::{volume_gain, volume_value};
use tutti_units::Db;

fn gain(raw: u32) -> f64 {
    volume_gain(ControlValue::new(raw)).get()
}

#[test]
fn full_scale_is_0_db_and_zero_is_silence() {
    // M2-125 Table 6, M2-121 Table 8: 0xFFFFFFFF is 0 dB, 0 is -infinity.
    assert_eq!(gain(0xFFFF_FFFF), 0.0);
    assert_eq!(gain(0), f64::NEG_INFINITY);
}

/// Spec: m2-125/5.1#1
#[test]
fn the_formula_is_40_log10_of_the_fraction_of_full_scale() {
    // M2-125 §5.1 at the 32-bit values of Table 6's rows: 40 * log10(v /
    // 0xFFFFFFFF), the first from 0.75394 and the others from powers of two
    // (20 * log10(2) = 6.0206).
    for (raw, want) in [
        (0xC104_1041, -4.9059),
        (0x8000_0000, -12.0412),
        (0x4000_0000, -24.0824),
        (0x2000_0000, -36.1236),
    ] {
        assert!((gain(raw) - want).abs() < 1e-3, "{raw:#x}: {}", gain(raw));
    }
}

/// Spec: m2-125/6.1.1#2
#[test]
fn a_per_note_volume_is_the_square_of_the_value() {
    // M2-125 §6.1.1: the square of the value is proportional to the volume, so half the scale
    // is a quarter of the amplitude and three quarters of it nine sixteenths.
    for (raw, amplitude) in [(0x8000_0000, 0.25), (0xC000_0000, 0.5625)] {
        let got = volume_gain(ControlValue::new(raw)).to_amplitude().get();
        assert!((got - amplitude).abs() < 1e-8, "{raw:#x}: {got}");
    }
}

/// Spec: m2-125/6.1.1#2
#[test]
fn the_value_of_a_gain_is_the_reverse_of_the_curve() {
    let raw = |db: f64| volume_value(Db::new(db)).map(ControlValue::get);
    assert_eq!(raw(0.0), Some(0xFFFF_FFFF));
    assert_eq!(raw(f64::NEG_INFINITY), Some(0));
    // -80 dB is a hundredth of full scale: 42 949 672.95.
    assert_eq!(raw(-80.0), Some(42_949_673));
    assert_eq!(raw(0.001), None);
    assert_eq!(raw(f64::NAN), None);
}
