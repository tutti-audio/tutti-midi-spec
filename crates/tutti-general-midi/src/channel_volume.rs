//! Channel Volume, CC 7 (General MIDI 2 section 3.3.4).

use tutti_midi1::U7;

/// Channel Volume before one is received: 100 (General MIDI 2 section 3.3.4; RP-003 p.3).
pub const DEFAULT: U7 = U7::new(100).unwrap();
