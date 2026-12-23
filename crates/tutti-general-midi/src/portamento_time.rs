//! Portamento Time, CC 5 and its LSB CC 37 (General MIDI 2 section 3.3.3), and the portamento
//! rate the section's figure recommends.

use tutti_midi1::U14;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_units::{Cents, Seconds, Semitones};

/// General MIDI 2 section 3.3.3's recommended portamento rate: (Portamento Time, cents a
/// millisecond), read off the figure, which has a logarithmic axis. The first and last are the
/// figure's axis ends, 1,000 and 0.01; the points between are where the curve crosses the
/// gridlines. An instrument may use a curve of its own.
pub const RATE_CURVE: [(f64, f64); 7] = [
    (0.0, 1000.0),
    (8.0, 30.0),
    (32.0, 8.0),
    (64.0, 2.0),
    (96.0, 0.5),
    (120.0, 0.1),
    (127.0, 0.01),
];

/// How fast a glide goes at the 14-bit Portamento Time `time`, in cents a millisecond:
/// [`RATE_CURVE`] interpolated in the logarithm. Time 0, the default, is the fastest.
#[must_use]
pub fn rate(time: U14) -> f64 {
    rate_from_steps(f64::from(time.get()))
}

/// [`rate`] at a position on the scale of 14 bits, `0.0..=16383.0`.
fn rate_from_steps(steps: f64) -> f64 {
    let at = (steps / 128.0).min(127.0);
    let i = RATE_CURVE
        .iter()
        .rposition(|&(v, _)| v <= at)
        .unwrap_or(0)
        .min(RATE_CURVE.len() - 2);
    let ((v0, r0), (v1, r1)) = (RATE_CURVE[i], RATE_CURVE[i + 1]);
    let along = ((at - v0) / (v1 - v0)).clamp(0.0, 1.0);
    r0 * libm::pow(r1 / r0, along)
}

/// How long a glide over `interval` takes at Portamento Time `time`: the interval's size over
/// [`rate`].
#[must_use]
pub fn glide_time(interval: Cents, time: U14) -> Seconds {
    glide_time_from_steps(interval, f64::from(time.get()))
}

/// [`glide_time`] at a Portamento Time on the scale of its 14 bits, `0.0..=16383.0`, which a
/// value of more than 14 bits reaches between the steps
/// ([`ControllerState::portamento_time_steps`](tutti_ump::controller_state::ControllerState::portamento_time_steps)).
#[must_use]
pub fn glide_time_from_steps(interval: Cents, steps: f64) -> Seconds {
    Seconds::new(libm::fabs(interval.get()) / (rate_from_steps(steps) * 1000.0))
}

/// [`glide_time_from_steps`] of the interval from key `from` to key `to`, 100 cents to the
/// key.
#[must_use]
pub fn glide_time_between(from: NoteNumber, to: NoteNumber, steps: f64) -> Seconds {
    let interval = Semitones::new(f64::from(from.get().abs_diff(to.get()))).to_cents();
    glide_time_from_steps(interval, steps)
}
