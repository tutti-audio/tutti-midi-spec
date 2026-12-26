//! How loud a channel is: Channel Volume and Expression (General MIDI 2 sections 3.3.4 and 3.3.6).
//!
//! Both are knobs from 0 to 127. Volume (CC 7) sets the overall loudness of a part. Expression
//! (CC 11) shapes it while the music plays, such as a swell.

use tutti_midi1::U7;
use tutti_units::{Amplitude, Normalized};

/// Returns how much to multiply a channel's sound by, from its volume and expression knobs.
///
/// Each argument is a knob's position from 0 (off) to 1 (full). Loudness grows with the square of
/// the position, as sections 3.3.4 and 3.3.6 ask. Both knobs full give no change, and either at 0
/// gives silence. In decibels this is `40 log10` of each position.
///
/// [`ControllerState`](tutti_ump::controller_state::ControllerState)'s `volume` and `expression`
/// methods return the positions.
///
/// # Examples
///
/// Half of each knob's travel is a quarter of the loudness:
///
/// ```
/// use tutti_general_midi::channel_volume::gain;
/// use tutti_units::{Amplitude, Normalized};
///
/// let full = Normalized::new(1.0).unwrap();
/// let half = Normalized::new(0.5).unwrap();
/// assert_eq!(gain(full, full), Amplitude::UNITY);
/// assert_eq!(gain(half, full).get(), 0.25);
/// ```
#[must_use]
pub fn gain(volume: Normalized, expression: Normalized) -> Amplitude {
    let position = volume.get() * expression.get();
    Amplitude::clamped(position * position)
}

/// The volume knob before any message moves it: 100 (section 3.3.4; RP-003 p.3).
pub const DEFAULT: U7 = U7::new(100).unwrap();
