//! The bank a Program Change selects from (M2-104 section 7.4.9).

use tutti_midi1::U7;

/// Which set of sounds a Program Change picks its sound from.
///
/// A *program* is one sound, numbered 0 to 127. A *bank* is a set of them, chosen by two
/// numbers. A MIDI 2.0 Program Change carries the bank when its Bank Valid bit is set (M2-104
/// section 7.4.9).
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::U7;
/// use tutti_ump::midi2::{Bank, ChannelVoice};
///
/// let bank = Bank { msb: U7::new(1).unwrap(), lsb: U7::new(0).unwrap() };
/// let change = ChannelVoice::ProgramChange { program: U7::new(9).unwrap(), bank: Some(bank) };
/// assert!(matches!(change, ChannelVoice::ProgramChange { bank: Some(_), .. }));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Bank {
    /// The most significant byte of the bank number.
    pub msb: U7,
    /// The least significant byte of the bank number.
    pub lsb: U7,
}
