//! How a zone's Member Channels take notes.

use tutti_midi_derive::WireEnum;

use crate::DataError;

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

impl ChannelResponse {
    /// The data of a Channel Response Type Notification, the one Profile
    /// Specific Data message of the Profile (M2-120 section 3.6.3): one byte.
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
