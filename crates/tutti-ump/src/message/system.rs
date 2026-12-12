//! The System Common and System Real Time messages (M2-104 section 7.6).

use crate::{U7, U14};

/// System Common and System Real Time messages (M2-104 §7.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum System {
    /// MIDI Time Code quarter frame: the byte `0nnndddd`.
    TimeCode(U7),
    /// Song Position Pointer, in MIDI beats.
    SongPosition(U14),
    /// Song Select.
    SongSelect(U7),
    /// Tune Request.
    TuneRequest,
    /// Timing Clock.
    TimingClock,
    /// Start.
    Start,
    /// Continue.
    Continue,
    /// Stop.
    Stop,
    /// Active Sensing.
    ActiveSensing,
    /// Reset.
    Reset,
}

impl System {
    /// How many Timing Clock messages make a quarter note (MIDI 1.0
    /// Detailed Specification, System Real Time Messages).
    pub const TIMING_CLOCKS_PER_QUARTER: u32 = 24;
}
