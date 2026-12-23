//! Channel Volume, CC 7 (General MIDI 2 section 3.3.4), and the level it gives with
//! Expression, CC 11 (section 3.3.6).

use tutti_midi1::U7;
use tutti_units::{Amplitude, Normalized};

/// The amplitude of a Channel at the positions `volume` and `expression` of their travel: each
/// is proportional to the square of its value (sections 3.3.4 and 3.3.6), `40 log10` of the
/// position in dB for each, so both full are unity and either at 0 is off. The positions are
/// [`ControllerState`](tutti_ump::controller_state::ControllerState)'s `volume` and
/// `expression`.
#[must_use]
pub fn gain(volume: Normalized, expression: Normalized) -> Amplitude {
    let position = volume.get() * expression.get();
    Amplitude::clamped(position * position)
}

/// Channel Volume before one is received: 100 (General MIDI 2 section 3.3.4; RP-003 p.3).
pub const DEFAULT: U7 = U7::new(100).unwrap();
