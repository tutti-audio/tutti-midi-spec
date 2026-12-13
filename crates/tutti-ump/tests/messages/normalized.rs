//! A velocity and a controller value as a position on `0..=1`: `get / MAX`.

use tutti_ump::channel_voice::{ControlValue, NoteVelocity};
use tutti_units::{Normalized, Velocity};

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
            NoteVelocity::new(raw).velocity().get(),
            f64::from(raw) / 65535.0
        );
    }
}

#[test]
fn a_controller_value_is_its_word_over_u32_max() {
    for raw in controller_samples() {
        assert_eq!(
            ControlValue::new(raw).normalized().get(),
            f64::from(raw) / f64::from(u32::MAX)
        );
    }
}

#[test]
fn the_bounds_of_the_wire_are_the_bounds_of_the_unit_interval() {
    assert_eq!(NoteVelocity::MIN.velocity(), Velocity::SILENT);
    assert_eq!(NoteVelocity::MAX.velocity(), Velocity::MAX);
    assert_eq!(
        ControlValue::MIN.normalized(),
        Normalized::new(0.0).unwrap()
    );
    assert_eq!(
        ControlValue::MAX.normalized(),
        Normalized::new(1.0).unwrap()
    );
}

/// M2-115 section 3 pins the minimum, the center and the maximum of the
/// 16-bit range. The wire's `CENTER` (`0x8000`) reads `32768/65535`, a hair
/// over 0.5.
#[test]
fn the_wire_center_is_a_hair_over_half() {
    assert_eq!(NoteVelocity::CENTER.velocity().get(), 32768.0 / 65535.0);
}
