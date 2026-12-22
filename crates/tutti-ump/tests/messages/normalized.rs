//! A velocity and a controller value as a position on `0..=1`: `get / MAX`.

use tutti_ump::midi2::{ControlValue, Velocity};
use tutti_units::{Normalized, RoundFrom, Velocity as UnitVelocity};

fn controller_samples() -> impl Iterator<Item = u32> {
    let edges = [
        0,
        1,
        2,
        0x7F,
        0x4000_0000,
        0x7FFF_FFFF,
        0x8000_0000,
        u32::MAX - 1,
        u32::MAX,
    ];
    let stride = (0..=u32::MAX).step_by(65_537);
    edges.into_iter().chain(stride)
}

#[test]
fn a_velocity_is_its_field_over_0xffff() {
    for raw in 0..=u16::MAX {
        assert_eq!(
            UnitVelocity::round_from(Velocity::new(raw)).get(),
            f64::from(raw) / 65535.0
        );
    }
}

#[test]
fn a_controller_value_is_its_word_over_u32_max() {
    for raw in controller_samples() {
        assert_eq!(
            Normalized::round_from(ControlValue::new(raw)).get(),
            f64::from(raw) / f64::from(u32::MAX)
        );
    }
}

#[test]
fn the_bounds_of_the_wire_are_the_bounds_of_the_unit_interval() {
    assert_eq!(
        UnitVelocity::round_from(Velocity::MIN),
        UnitVelocity::SILENT
    );
    assert_eq!(UnitVelocity::round_from(Velocity::MAX), UnitVelocity::MAX);
    assert_eq!(
        Normalized::round_from(ControlValue::MIN),
        Normalized::new(0.0).unwrap()
    );
    assert_eq!(
        Normalized::round_from(ControlValue::MAX),
        Normalized::new(1.0).unwrap()
    );
}

/// M2-115 section 3 pins the minimum, the center and the maximum of the
/// 16-bit range. The wire's `CENTER` (`0x8000`) reads `32768/65535`, a hair
/// over 0.5.
#[test]
fn the_wire_center_is_a_hair_over_half() {
    assert_eq!(
        UnitVelocity::round_from(Velocity::CENTER).get(),
        32768.0 / 65535.0
    );
}

/// Every 16-bit velocity survives the trip to `0..=1` and back.
#[test]
fn every_velocity_field_survives_the_round_trip() {
    for raw in 0..=u16::MAX {
        let unit = UnitVelocity::round_from(Velocity::new(raw));
        assert_eq!(Velocity::round_from(unit).get(), raw);
    }
}

/// A velocity on `0..=1` lands on the nearest step: within half of `1 / 0xFFFF` of the value,
/// with the ends exact.
#[test]
fn a_unit_velocity_lands_on_the_nearest_field_step() {
    assert_eq!(Velocity::round_from(UnitVelocity::SILENT), Velocity::MIN);
    assert_eq!(Velocity::round_from(UnitVelocity::MAX), Velocity::MAX);
    for i in 0..=10_000u32 {
        let v = f64::from(i) / 10_000.0;
        let field = Velocity::round_from(UnitVelocity::new(v).unwrap()).get();
        let error = (f64::from(field) - v * 65535.0).abs();
        assert!(error <= 0.5, "{v}: {field} is {error} steps away");
    }
}

/// Every sampled controller word survives the trip to `0..=1` and back.
#[test]
fn every_controller_word_survives_the_round_trip() {
    for raw in controller_samples() {
        let unit = Normalized::round_from(ControlValue::new(raw));
        assert_eq!(ControlValue::round_from(unit).get(), raw);
    }
}

/// A position on `0..=1` lands on the nearest word: within half a step, with the ends and the
/// centre exact.
#[test]
fn a_position_lands_on_the_nearest_controller_word() {
    let rounded = |v: f64| ControlValue::round_from(Normalized::new(v).unwrap()).get();
    assert_eq!(rounded(0.0), 0);
    assert_eq!(rounded(1.0), u32::MAX);
    assert_eq!(rounded(0.5), 0x8000_0000);
    for i in 0..=10_000u32 {
        let v = f64::from(i) / 10_000.0;
        let error = (f64::from(rounded(v)) - v * f64::from(u32::MAX)).abs();
        assert!(error <= 0.5, "{v}: {error} steps away");
    }
}
