//! Where a channel sits between the left and right speakers: Pan (General MIDI 2 section 3.3.5,
//! RP-036).
//!
//! Pan is CC 10, with its finer half in CC 42.

use tutti_midi1::{U7, U14};
use tutti_units::Pan;

/// The pan knob before any message moves it: 64, the middle (section 3.3.5).
pub const DEFAULT: U7 = U7::new(64).unwrap();

/// Returns where the sound goes, from the pan knob's 14-bit value.
///
/// A 14-bit value runs from 0 to 16383, finer than the 128 steps of CC 10 alone. RP-036 treats the
/// steps 0 and 1 both as hard left, so that 64 is exactly the middle and 127 is hard right. It
/// does this by taking away 1 step of 128 and stopping at zero.
///
/// The gain of each side follows a quarter circle: left is `cos` and right is `sin` of
/// `Pi/2 * (pan + 1) / 2`, so total loudness does not change as the sound moves.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::pan::stereo_position;
/// use tutti_midi1::{U7, U14};
/// use tutti_units::Pan;
///
/// assert_eq!(stereo_position(U14::MIN), Pan::LEFT);
/// assert_eq!(stereo_position(U14::CENTER), Pan::NEUTRAL);
/// assert_eq!(stereo_position(U14::MAX), Pan::RIGHT);
/// ```
#[must_use]
pub fn stereo_position(value: U14) -> Pan {
    stereo_position_from_steps(f64::from(value.get()))
}

/// Returns where the sound goes, from a pan value of 7 bits, as a key-based controller gives
/// one: the value is the MSB of the 14-bit pan, with an LSB of zero.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::pan::stereo_position_from_msb;
/// use tutti_midi1::U7;
/// use tutti_units::Pan;
///
/// assert_eq!(stereo_position_from_msb(U7::new(64).unwrap()), Pan::NEUTRAL);
/// assert_eq!(stereo_position_from_msb(U7::MAX), Pan::RIGHT);
/// ```
#[must_use]
pub fn stereo_position_from_msb(msb: U7) -> Pan {
    stereo_position_from_steps(f64::from(msb.get()) * 128.0)
}

/// Returns where the sound goes, from a pan value between the 14-bit steps.
///
/// This is [`stereo_position`] for values finer than 14 bits, as MIDI 2.0 sends them. `steps` is on
/// the 14-bit scale, `0.0..=16383.0`.
/// `ChannelSettings::pan_steps` gives
/// it.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::pan::stereo_position_from_steps;
/// use tutti_units::Pan;
///
/// assert_eq!(stereo_position_from_steps(8192.0), Pan::NEUTRAL);
/// ```
#[must_use]
pub fn stereo_position_from_steps(steps: f64) -> Pan {
    const SPAN: f64 = 126.0 * 128.0;
    let along = ((steps - 128.0) / SPAN).clamp(0.0, 1.0);
    Pan::clamped(2.0 * along - 1.0)
}
