//! The Device ID byte of a MIDI-CI message (M2-101 §3.2).

use tutti_midi1::MidiChannel;

/// The Device ID byte of a message (M2-101 §3.2 and Table 5): which Channel,
/// Group or Function Block it is to or from.
///
/// `00` to `0F` address MIDI Channels 1 to 16, `7E` the Group and `7F` the
/// Function Block; `10` to `7D` are reserved, and a reserved value is not one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CiDeviceId {
    /// One MIDI Channel of the Group (`0x00..=0x0F`).
    Channel(MidiChannel),
    /// The whole Group, not channelized (`0x7E`).
    Group,
    /// The whole Function Block, not channelized (`0x7F`), the default of an
    /// inquiry and its reply.
    FunctionBlock,
}

impl CiDeviceId {
    /// The Device ID, or `None` for a reserved value (`0x10..=0x7D`) or one with
    /// the top bit set.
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

    /// The Device ID byte.
    #[must_use]
    pub const fn get(self) -> u8 {
        match self {
            Self::Channel(channel) => channel.get(),
            Self::Group => 0x7E,
            Self::FunctionBlock => 0x7F,
        }
    }
}

/// A Device ID that is no Channel: the whole Group or the whole Function Block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Whole {
    /// The Group, not channelized (`0x7E`).
    Group,
    /// The Function Block, not channelized (`0x7F`).
    FunctionBlock,
}

impl From<Whole> for CiDeviceId {
    fn from(whole: Whole) -> Self {
        match whole {
            Whole::Group => Self::Group,
            Whole::FunctionBlock => Self::FunctionBlock,
        }
    }
}

/// A raw value that is not a Device ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0} ({0:#04x}) is not a MIDI-CI Device ID (reserved)")]
pub struct CiDeviceIdError(pub u8);

impl TryFrom<u8> for CiDeviceId {
    type Error = CiDeviceIdError;

    fn try_from(raw: u8) -> Result<Self, CiDeviceIdError> {
        Self::new(raw).ok_or(CiDeviceIdError(raw))
    }
}

impl From<CiDeviceId> for u8 {
    fn from(id: CiDeviceId) -> u8 {
        id.get()
    }
}
