//! What a General MIDI 2 receiver starts with and how it reads the controllers whose law the
//! specification gives (General MIDI 2 v1.2a; RP-036 for the pan law).
//!
//! The values here are a receiver's. A message's bytes are in
//! [`control_change`](crate::control_change) and [`parameter_number`](crate::parameter_number).

use tutti_units::{Cents, Normalized, Pan, Seconds};

use crate::parameter_number::PitchBendSensitivity;
use crate::{U7, U14};

/// Channel Volume (CC 7) before one is received (General MIDI 2 section 3.3.4).
pub const DEFAULT_VOLUME: U7 = U7::new(100).unwrap();

/// Pan (CC 10) before one is received (General MIDI 2 section 3.3.5): the centre.
pub const DEFAULT_PAN: U7 = U7::new(64).unwrap();

/// Expression (CC 11) before one is received (General MIDI 2 section 3.3.6).
pub const DEFAULT_EXPRESSION: U7 = U7::new(127).unwrap();

/// The product of the positions of [`DEFAULT_VOLUME`] and [`DEFAULT_EXPRESSION`], read as
/// 14-bit values with a zero LSB: the level of a channel nothing has changed.
pub const DEFAULT_LEVEL: Normalized = Normalized::clamped(
    (DEFAULT_VOLUME.get() as f64 * 128.0 / U14::MAX.get() as f64)
        * (DEFAULT_EXPRESSION.get() as f64 * 128.0 / U14::MAX.get() as f64),
);

/// The Pitch Bend Sensitivity of General MIDI: 2 semitones (RP-003; General MIDI 2 section
/// 3.4.1).
pub const DEFAULT_BEND_RANGE: PitchBendSensitivity =
    PitchBendSensitivity::from_semitones(U7::new(2).unwrap());

/// What a full Modulation Wheel spans until RPN 5 says otherwise (General MIDI 2 section
/// 3.4.4: 00H/40H, +/-50 cents).
pub const DEFAULT_MODULATION_RANGE: Cents = Cents::new(50.0);

/// The depth of modulation at wheel position `wheel` over the Modulation Depth Range `range`:
/// the range at the wheel's maximum, linear in cents (General MIDI 2 section 3.3.2).
#[must_use]
pub fn modulation_depth(wheel: Normalized, range: Cents) -> Cents {
    range * wheel.get()
}

/// The stereo position of the 14-bit Pan (CC 10 and 42), by RP-036: the effective range for
/// CC 10 is 1 to 127, values 0 and 1 both pan hard left, and the recommended method is to
/// subtract 1 and saturate at zero, so 64 is true centre (`Pan::CENTER`), 0 and 1 are
/// `Pan::LEFT` and 127 is `Pan::RIGHT`. The subtracted 1 is 128 of the 14-bit steps.
///
/// The left and right gains are `cos` and `sin` of `Pi/2` times `(pan + 1) / 2`: RP-036's
/// `cos (Pi/2 * max(0,CC#10 - 1)/126)` and the `sin`. Constant power.
#[must_use]
pub fn pan(value: U14) -> Pan {
    pan_from_steps(f64::from(value.get()))
}

/// [`pan`] at a position on the scale of its 14 bits, `0.0..=16383.0`, which a value of more
/// than 14 bits reaches between the steps.
#[must_use]
pub fn pan_from_steps(steps: f64) -> Pan {
    const SPAN: f64 = 126.0 * 128.0;
    let along = ((steps - 128.0) / SPAN).clamp(0.0, 1.0);
    Pan::clamped(2.0 * along - 1.0)
}

/// General MIDI 2 section 3.3.3's recommended portamento rate: (Portamento Time, cents a
/// millisecond), read off the figure, which has a logarithmic axis. The first and last are the
/// figure's axis ends, 1,000 and 0.01; the points between are where the curve crosses the
/// gridlines. An instrument may use a curve of its own.
pub const PORTAMENTO_RATE: [(f64, f64); 7] = [
    (0.0, 1000.0),
    (8.0, 30.0),
    (32.0, 8.0),
    (64.0, 2.0),
    (96.0, 0.5),
    (120.0, 0.1),
    (127.0, 0.01),
];

/// How fast a glide goes at the 14-bit Portamento Time `time` (CC 5 and 37), in cents a
/// millisecond: [`PORTAMENTO_RATE`] interpolated in the logarithm. Time 0, the default, is the
/// fastest.
#[must_use]
pub fn portamento_rate(time: U14) -> f64 {
    rate_from_steps(f64::from(time.get()))
}

/// [`portamento_rate`] at a position on the scale of 14 bits, `0.0..=16383.0`.
fn rate_from_steps(steps: f64) -> f64 {
    let at = (steps / 128.0).min(127.0);
    let i = PORTAMENTO_RATE
        .iter()
        .rposition(|&(v, _)| v <= at)
        .unwrap_or(0)
        .min(PORTAMENTO_RATE.len() - 2);
    let ((v0, r0), (v1, r1)) = (PORTAMENTO_RATE[i], PORTAMENTO_RATE[i + 1]);
    let along = ((at - v0) / (v1 - v0)).clamp(0.0, 1.0);
    r0 * libm::pow(r1 / r0, along)
}

/// How long a glide over `interval` takes at Portamento Time `time`: the interval's size over
/// [`portamento_rate`].
#[must_use]
pub fn glide_time(interval: Cents, time: U14) -> Seconds {
    glide_time_from_steps(interval, f64::from(time.get()))
}

/// [`glide_time`] at a Portamento Time on the scale of its 14 bits, `0.0..=16383.0`, which a
/// value of more than 14 bits reaches between the steps.
#[must_use]
pub fn glide_time_from_steps(interval: Cents, steps: f64) -> Seconds {
    Seconds::new(libm::fabs(interval.get()) / (rate_from_steps(steps) * 1000.0))
}

#[cfg(test)]
mod tests;
