//! The Reverb and Chorus Send Levels, CC 91 and CC 93 (General MIDI 2 sections 3.3.19 and
//! 3.3.20).

use tutti_midi1::U7;
use tutti_ump::midi2::ControlValue;
use tutti_units::Amplitude;

/// The Reverb Send Level before one is received: 40 (section 3.3.19).
pub const DEFAULT_REVERB: U7 = U7::new(40).unwrap();

/// The Chorus Send Level before one is received: 0 (section 3.3.20).
pub const DEFAULT_CHORUS: U7 = U7::MIN;

/// The level of a send at `value`: linear in amplitude, off at 0 and 100 % at 127, so a MIDI
/// 1.0 value `v` sends `v / 127` (sections 3.3.19 and 3.3.20). A
/// [`ControllerState`](tutti_ump::controller_state::ControllerState) keeps the two values.
#[must_use]
pub fn level(value: ControlValue) -> Amplitude {
    Amplitude::clamped(value.to_u7_steps() / 127.0)
}
