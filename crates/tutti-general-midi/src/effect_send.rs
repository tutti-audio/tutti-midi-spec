//! How much of a channel goes to the shared reverb and chorus (General MIDI 2 sections 3.3.19 and
//! 3.3.20).
//!
//! A *send* is a copy of a channel's sound that goes into a shared effect. CC 91 sets the reverb
//! send and CC 93 the chorus send.

use tutti_midi1::U7;
use tutti_ump::midi2::ControlValue;
use tutti_units::Amplitude;

/// The reverb send before any message moves it: 40 (section 3.3.19).
pub const DEFAULT_REVERB: U7 = U7::new(40).unwrap();

/// The chorus send before any message moves it: 0, which is off (section 3.3.20).
pub const DEFAULT_CHORUS: U7 = U7::MIN;

/// Returns how much of a channel's sound goes into the effect at knob position `value`.
///
/// The result grows evenly with the knob: 0 is off and full is the whole sound. A MIDI 1.0 value `v`
/// sends `v / 127` of it. A [`ControllerState`](tutti_ump::controller_state::ControllerState) keeps
/// both knobs.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::effect_send::level;
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::Amplitude;
///
/// assert_eq!(level(ControlValue::MAX), Amplitude::UNITY);
/// assert_eq!(level(ControlValue::new(0)), Amplitude::SILENT);
/// ```
#[must_use]
pub fn level(value: ControlValue) -> Amplitude {
    Amplitude::clamped(value.to_u7_steps() / 127.0)
}
