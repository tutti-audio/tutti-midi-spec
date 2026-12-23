//! Expression, CC 11 (General MIDI 2 section 3.3.6).

use tutti_midi1::U7;

/// Expression before one is received: 127 (General MIDI 2 section 3.3.6).
pub const DEFAULT: U7 = U7::new(127).unwrap();
