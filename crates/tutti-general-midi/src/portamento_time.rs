//! How fast one note slides to the next: Portamento Time (General MIDI 2 section 3.3.3).
//!
//! *Portamento* is a glide from one pitch to the next. CC 5, with its finer half in CC 37, sets how
//! slow it is.

use tutti_midi1::U14;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_units::{Cents, Seconds, Semitones};

/// The recommended glide speed at seven settings of the knob, as
/// `(setting, cents per millisecond)`.
///
/// The points are read from the figure in section 3.3.3, which has a logarithmic axis. The two
/// ends are the ends of the figure's axis, 1,000 and 0.01, and the others are where the curve
/// crosses its grid lines. An instrument may use a curve of its own.
pub const RATE_CURVE: [(f64, f64); 7] = [
    (0.0, 1000.0),
    (8.0, 30.0),
    (32.0, 8.0),
    (64.0, 2.0),
    (96.0, 0.5),
    (120.0, 0.1),
    (127.0, 0.01),
];

/// Returns how fast a glide goes at Portamento Time `time`, in cents per millisecond.
///
/// It reads [`RATE_CURVE`] and fills the gaps between its points evenly on a logarithmic scale.
/// Setting 0, the default, is the fastest.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::portamento_time::rate;
/// use tutti_midi1::U14;
///
/// assert_eq!(rate(U14::MIN), 1000.0);
/// assert!(rate(U14::MAX) < rate(U14::MIN));
/// ```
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

/// Returns how long a glide over `interval` takes at Portamento Time `time`.
///
/// It is the size of the interval divided by [`rate`].
///
/// # Examples
///
/// A glide of 1000 cents, which is 10 keys, at the fastest setting:
///
/// ```
/// use tutti_general_midi::portamento_time::glide_time;
/// use tutti_midi1::U14;
/// use tutti_units::{Cents, Seconds};
///
/// assert_eq!(glide_time(Cents::new(1000.0), U14::MIN), Seconds::new(0.001));
/// ```
#[must_use]
pub fn glide_time(interval: Cents, time: U14) -> Seconds {
    glide_time_from_steps(interval, f64::from(time.get()))
}

/// Returns how long a glide takes, from a setting between the 14-bit steps.
///
/// This is [`glide_time`] for values finer than 14 bits. `steps` is on the 14-bit scale,
/// `0.0..=16383.0`.
/// [`ControllerState::portamento_time_steps`](tutti_ump::controller_state::ControllerState::portamento_time_steps)
/// gives it.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::portamento_time::glide_time_from_steps;
/// use tutti_units::{Cents, Seconds};
///
/// assert_eq!(glide_time_from_steps(Cents::new(-1000.0), 0.0), Seconds::new(0.001));
/// ```
#[must_use]
pub fn glide_time_from_steps(interval: Cents, steps: f64) -> Seconds {
    Seconds::new(libm::fabs(interval.get()) / (rate_from_steps(steps) * 1000.0))
}

/// Returns how long a glide from key `from` to key `to` takes.
///
/// Two neighbouring keys are 100 cents apart. The direction does not matter. `steps` is as for
/// [`glide_time_from_steps`].
///
/// # Examples
///
/// ```
/// use tutti_general_midi::portamento_time::glide_time_between;
/// use tutti_midi1::channel_voice::NoteNumber;
///
/// let c4 = NoteNumber::new(60).unwrap();
/// let c5 = NoteNumber::new(72).unwrap();
/// assert_eq!(glide_time_between(c4, c5, 0.0), glide_time_between(c5, c4, 0.0));
/// ```
#[must_use]
pub fn glide_time_between(from: NoteNumber, to: NoteNumber, steps: f64) -> Seconds {
    let interval = Semitones::new(f64::from(from.get().abs_diff(to.get()))).to_cents();
    glide_time_from_steps(interval, steps)
}
