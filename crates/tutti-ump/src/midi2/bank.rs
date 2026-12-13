//! A Program Change's bank (M2-104 section 7.4.9).

use tutti_midi1::U7;

/// A bank number (most and least significant bytes) that a MIDI 2.0 Program Change selects
/// before the program (M2-104 section 7.4.9). It is absent when the message's Bank Valid bit is
/// clear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Bank {
    /// Bank MSB.
    pub msb: U7,
    /// Bank LSB.
    pub lsb: U7,
}
