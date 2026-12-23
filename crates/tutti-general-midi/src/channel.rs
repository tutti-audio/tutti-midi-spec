//! Melody Channels and Rhythm Channels (General MIDI 2 section 2.4).

use tutti_midi1::{MidiChannel, U7};

/// What a Channel is to a General MIDI 2 receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Role {
    /// A Melody Channel: it selects from the GM2 Sound Set.
    Melody,
    /// A Rhythm Channel: it selects from the GM2 Percussion Sound Set.
    Rhythm,
}

/// The Bank Select MSB of the GM2 Percussion Sound Set, 78H (sections 2.4 and 3.3.1).
pub const PERCUSSION_BANK: U7 = U7::new(0x78).unwrap();

/// The Bank Select MSB of the GM2 Sound Set, 79H (sections 2.4 and 3.3.1).
pub const SOUND_SET_BANK: U7 = U7::new(0x79).unwrap();

impl Role {
    /// The role a Bank Select of MSB `msb` asks for at the next Program Change (section
    /// 3.3.1): 78H a Rhythm Channel, 79H a Melody Channel, and `None` for any other bank,
    /// which leaves the role.
    #[must_use]
    pub const fn from_bank_msb(msb: U7) -> Option<Self> {
        match msb.get() {
            0x78 => Some(Self::Rhythm),
            0x79 => Some(Self::Melody),
            _ => None,
        }
    }
}

/// The Channel that starts as a Rhythm Channel: Channel 10 (General MIDI 2 section 2.4).
pub const DEFAULT_RHYTHM_CHANNEL: MidiChannel = MidiChannel::new(9).unwrap();

/// The other Channel that Bank Select switches between the roles besides
/// [`DEFAULT_RHYTHM_CHANNEL`]: Channel 11 (section 3.3.1).
pub const SECOND_RHYTHM_CHANNEL: MidiChannel = MidiChannel::new(10).unwrap();

/// The role `channel` starts in: Channel 10 is a Rhythm Channel and the others are Melody
/// Channels, Channel 11 included (General MIDI 2 section 2.4).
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
