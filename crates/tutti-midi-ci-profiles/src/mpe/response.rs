//! How the Member Channels of a zone take notes.

use tutti_midi_derive::WireEnum;

use crate::profile_details::DataError;

/// How a receiver's Member Channels take notes (M2-120 section 3.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, WireEnum)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ChannelResponse {
    /// A Member Channel plays any number of notes at once.
    #[default]
    #[wire(0x00)]
    Polyphonic,
    /// A Member Channel plays one note at a time, and a new one stops the old.
    #[wire(0x01)]
    Monophonic,
}

/// What a note starting on a Member Channel does to the notes already on it (M2-120 §3.6.1,
/// §3.6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteStart {
    /// The note starts and the others go on sounding.
    Adds,
    /// The note stops the older one, possibly with a legato transition between them.
    StopsOlder,
}

impl ChannelResponse {
    /// Returns what a new note does on a Member Channel that has `sounding` notes: with a polyphonic
    /// response it starts a note of its own (M2-120 §3.6.1), and with a monophonic one it stops
    /// the older note when one is playing (§3.6.2).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::mpe::{ChannelResponse, NoteStart};
    ///
    /// assert_eq!(ChannelResponse::Monophonic.note_start(true), NoteStart::StopsOlder);
    /// assert_eq!(ChannelResponse::Polyphonic.note_start(true), NoteStart::Adds);
    /// ```
    #[must_use]
    pub const fn note_start(self, sounding: bool) -> NoteStart {
        match (self, sounding) {
            (Self::Monophonic, true) => NoteStart::StopsOlder,
            _ => NoteStart::Adds,
        }
    }

    /// Returns the data of a Channel Response Type Notification, the one Profile
    /// Specific Data message of the Profile (M2-120 section 3.6.3): one byte.
    ///
    /// # Examples
    ///
    /// See the example on [`from_data`](Self::from_data).
    #[inline]
    #[must_use]
    pub const fn to_data(self) -> [u8; 1] {
        [self.get()]
    }

    /// Reads the data of a Channel Response Type Notification.
    ///
    /// # Errors
    ///
    /// [`DataError`] for anything but its one byte, `0x00` or `0x01`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::mpe::ChannelResponse;
    ///
    /// let data = ChannelResponse::Monophonic.to_data();
    /// assert_eq!(data, [0x01]);
    /// assert_eq!(ChannelResponse::from_data(&data), Ok(ChannelResponse::Monophonic));
    /// ```
    pub fn from_data(data: &[u8]) -> Result<Self, DataError> {
        let &[byte] = data else {
            return Err(DataError::Length {
                expected: 1,
                got: data.len(),
            });
        };
        Self::new(byte).ok_or(DataError::Undefined {
            index: 0,
            value: byte,
        })
    }
}

#[cfg(test)]
mod tests;
