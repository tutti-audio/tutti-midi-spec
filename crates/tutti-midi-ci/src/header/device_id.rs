//! The Device ID byte of a message (M2-101 §3.2).

use tutti_midi1::MidiChannel;

/// Which part of a device a message is about: one Channel, the Group or the Function Block
/// (M2-101 §3.2, Table 5).
///
/// `0x10` to `0x7D` are reserved.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
///
/// assert_eq!(DeviceId::new(0x7F), Some(DeviceId::FunctionBlock));
/// assert_eq!(DeviceId::Group.get(), 0x7E);
/// assert_eq!(DeviceId::new(0x10), None);
/// assert!(DeviceId::try_from(0x10).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviceId {
    /// One Channel of the Group (`0x00..=0x0F`).
    Channel(MidiChannel),
    /// The whole Group (`0x7E`).
    Group,
    /// The whole Function Block (`0x7F`), the usual address.
    FunctionBlock,
}

impl DeviceId {
    /// Returns the Device ID of a byte, or `None` for a reserved or too large one.
    ///
    /// See the [`DeviceId`] example.
    #[must_use]
    pub const fn new(raw: u8) -> Option<Self> {
        match raw {
            0x7E => Some(Self::Group),
            0x7F => Some(Self::FunctionBlock),
            _ => match MidiChannel::new(raw) {
                Some(channel) => Some(Self::Channel(channel)),
                None => None,
            },
        }
    }

    /// Returns the byte.
    ///
    /// See the [`DeviceId`] example.
    #[must_use]
    pub const fn get(self) -> u8 {
        match self {
            Self::Channel(channel) => channel.get(),
            Self::Group => 0x7E,
            Self::FunctionBlock => 0x7F,
        }
    }
}

/// A byte that is not a Device ID (M2-101 §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("{0} ({0:#04x}) is not a MIDI-CI Device ID (reserved)")]
pub struct DeviceIdError(pub u8);

impl TryFrom<u8> for DeviceId {
    type Error = DeviceIdError;

    fn try_from(raw: u8) -> Result<Self, DeviceIdError> {
        Self::new(raw).ok_or(DeviceIdError(raw))
    }
}

impl From<DeviceId> for u8 {
    fn from(id: DeviceId) -> u8 {
        id.get()
    }
}
