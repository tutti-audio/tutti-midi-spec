//! Pitch Bend Sensitivity, RPN 0 (General MIDI 2 section 3.4.1).

use tutti_midi1::U7;
use tutti_midi1::parameter_number::PitchBendSensitivity;

/// The Pitch Bend Sensitivity before RPN 0 says otherwise: 2 semitones (RP-003 p.3; General
/// MIDI 2 section 3.4.1).
pub const DEFAULT: PitchBendSensitivity = PitchBendSensitivity::from_semitones(U7::new(2).unwrap());
