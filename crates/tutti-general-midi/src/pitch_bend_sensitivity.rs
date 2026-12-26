//! How far the pitch wheel reaches: Pitch Bend Sensitivity (General MIDI 2 section 3.4.1).
//!
//! A player sets it with RPN 0, a numbered setting that a few messages select and fill in.

use tutti_midi1::U7;
use tutti_midi1::parameter_number::PitchBendSensitivity;

/// The pitch wheel's reach before any message changes it: 2 semitones, or two keys, each way
/// (RP-003 p.3; section 3.4.1).
pub const DEFAULT: PitchBendSensitivity = PitchBendSensitivity::from_semitones(U7::new(2).unwrap());
