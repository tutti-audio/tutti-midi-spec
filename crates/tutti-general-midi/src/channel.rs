//! Which channels play drums and which play melody (General MIDI 2 section 2.4).
//!
//! A *channel* is one of 16 parts that play side by side. A melody channel plays one instrument
//! across the keyboard. A rhythm channel plays a drum kit, one drum to each key. The specification
//! calls these roles Melody Channel and Rhythm Channel.

use tutti_midi1::{MidiChannel, U7};

/// Whether a channel plays melody or drums.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Role {
    /// A Melody Channel: it picks its instrument from the GM2 Sound Set.
    Melody,
    /// A Rhythm Channel: it picks a drum kit from the GM2 Percussion Sound Set.
    Rhythm,
}

/// The bank number that selects the drum kits: 78H (sections 2.4 and 3.3.1).
///
/// A *bank* is a group of instruments, chosen by the Bank Select message before a program number.
pub const PERCUSSION_BANK: U7 = U7::new(0x78).unwrap();

/// The bank number that selects the melody instruments: 79H (sections 2.4 and 3.3.1).
pub const SOUND_SET_BANK: U7 = U7::new(0x79).unwrap();

impl Role {
    /// Returns the role that a bank number asks for, or `None` if it asks for none.
    ///
    /// The role changes at the next Program Change, which is the message that picks an instrument.
    /// The argument is the high half of Bank Select (its MSB). 78H asks for drums, 79H for melody, and any
    /// other bank leaves the role as it was (section 3.3.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::channel::{PERCUSSION_BANK, Role};
    /// use tutti_midi1::U7;
    ///
    /// assert_eq!(Role::from_bank_msb(PERCUSSION_BANK), Some(Role::Rhythm));
    /// assert_eq!(Role::from_bank_msb(U7::MIN), None);
    /// ```
    #[must_use]
    pub const fn from_bank_msb(msb: U7) -> Option<Self> {
        match msb.get() {
            0x78 => Some(Self::Rhythm),
            0x79 => Some(Self::Melody),
            _ => None,
        }
    }
}

/// The channel that plays drums from the start: Channel 10 (section 2.4).
///
/// [`MidiChannel`] counts from 0, so this is channel number 9.
pub const DEFAULT_RHYTHM_CHANNEL: MidiChannel = MidiChannel::new(9).unwrap();

/// The other channel that can switch between melody and drums: Channel 11 (section 3.3.1).
pub const SECOND_RHYTHM_CHANNEL: MidiChannel = MidiChannel::new(10).unwrap();

/// Returns the role that `channel` starts in.
///
/// Channel 10 starts with drums. Every other channel, Channel 11 included, starts with melody
/// (section 2.4).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::channel::{Role, default_role};
/// use tutti_midi1::MidiChannel;
///
/// assert_eq!(default_role(MidiChannel::new(9).unwrap()), Role::Rhythm);
/// assert_eq!(default_role(MidiChannel::new(10).unwrap()), Role::Melody);
/// ```
#[must_use]
pub const fn default_role(channel: MidiChannel) -> Role {
    if channel.get() == DEFAULT_RHYTHM_CHANNEL.get() {
        Role::Rhythm
    } else {
        Role::Melody
    }
}

#[cfg(test)]
mod tests;
