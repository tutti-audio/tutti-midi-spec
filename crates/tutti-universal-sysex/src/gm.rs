//! General MIDI (Universal Non-Real Time System Exclusive sub-ID#1 `09`; M1 p.52 for Level 1, GM2
//! section 4.9 for Level 2).

/// General MIDI System On or Off.
///
/// Specification: M1 p.52 and Table VIIa (T-8), sub-ID#1 `09`; GM2 section 4.9.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// `09 01`, GM1 System On (M1 p.52; GM2 section 4.9.2): the device goes to General
    /// MIDI System Level 1's initial status.
    SystemOn,
    /// `09 02`, GM System Off (M1 p.52; GM2 section 4.9.3): a device with another
    /// initialized mode returns to it; a device that is exclusively GM ignores it.
    SystemOff,
    /// `09 03`, GM2 System On (GM2 section 4.9.1): the device goes to General MIDI System
    /// Level 2's initial status.
    Level2SystemOn,
}
