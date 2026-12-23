//! Melody Channels and Rhythm Channels (General MIDI 2 section 2.4).

use tutti_midi1::MidiChannel;

/// What a Channel is to a General MIDI 2 receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Role {
    /// A Melody Channel: it selects from the GM2 Sound Set.
    Melody,
    /// A Rhythm Channel: it selects from the GM2 Percussion Sound Set.
    Rhythm,
}

/// The Channel that starts as a Rhythm Channel: Channel 10 (General MIDI 2 section 2.4).
pub const DEFAULT_RHYTHM_CHANNEL: MidiChannel = MidiChannel::new(9).unwrap();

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
