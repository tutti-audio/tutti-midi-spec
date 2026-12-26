//! Expression, CC 11: a second volume knob that shapes loudness while music plays (General MIDI 2
//! section 3.3.6).
//!
//! [`channel_volume::gain`](crate::channel_volume::gain) turns it into loudness.

use tutti_midi1::U7;

/// The expression knob before any message moves it: 127, which is full (section 3.3.6).
pub const DEFAULT: U7 = U7::new(127).unwrap();
