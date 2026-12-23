//! Pan, CC 10 and its LSB CC 42 (General MIDI 2 section 3.3.5), by the formula of RP-036.

use tutti_midi1::{U7, U14};
use tutti_units::Pan;

/// Pan before one is received: 64, the centre (General MIDI 2 section 3.3.5).
pub const DEFAULT: U7 = U7::new(64).unwrap();

/// The stereo position of the 14-bit Pan, by RP-036: the effective range for CC 10 is 1 to
/// 127, values 0 and 1 both pan hard left, and the recommended method is to subtract 1 and
/// saturate at zero, so 64 is true centre (`Pan::CENTER`), 0 and 1 are `Pan::LEFT` and 127 is
/// `Pan::RIGHT`. The subtracted 1 is 128 of the 14-bit steps.
///
/// The left and right gains are `cos` and `sin` of `Pi/2` times `(pan + 1) / 2`: RP-036's
/// `cos (Pi/2 * max(0,CC#10 - 1)/126)` and the `sin`. Constant power.
#[must_use]
pub fn stereo_position(value: U14) -> Pan {
    stereo_position_from_steps(f64::from(value.get()))
}

/// [`stereo_position`] at a position on the scale of its 14 bits, `0.0..=16383.0`, which a
/// value of more than 14 bits reaches between the steps
/// ([`ControllerState::pan_steps`](tutti_ump::controller_state::ControllerState::pan_steps)).
#[must_use]
pub fn stereo_position_from_steps(steps: f64) -> Pan {
    const SPAN: f64 = 126.0 * 128.0;
    let along = ((steps - 128.0) / SPAN).clamp(0.0, 1.0);
    Pan::clamped(2.0 * along - 1.0)
}
