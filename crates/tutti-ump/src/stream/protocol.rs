//! The MIDI Protocol of a stream (M2-104 section 7.1.6.2).

use crate::reserved::Reserved;

/// The MIDI Protocol of a stream (section 7.1.6.2). A Protocol number the table
/// reserves is a [`MaybeReserved::Reserved`](crate::reserved::MaybeReserved::Reserved) of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Protocol {
    /// MIDI 1.0 (`0x01`).
    Midi1 = 0x01,
    /// MIDI 2.0 (`0x02`).
    Midi2 = 0x02,
}

/// The Protocol as M2-104 names it (section 3): `MIDI 1.0` or `MIDI 2.0`.
impl core::fmt::Display for Protocol {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Midi1 => "MIDI 1.0",
            Self::Midi2 => "MIDI 2.0",
        })
    }
}

impl TryFrom<u8> for Protocol {
    type Error = Reserved;

    /// The Protocol a byte names: `0x01` MIDI 1.0, `0x02` MIDI 2.0, any other
    /// value the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            0x01 => Ok(Self::Midi1),
            0x02 => Ok(Self::Midi2),
            n => Err(Reserved::wire(n)),
        }
    }
}

impl From<Protocol> for u8 {
    fn from(protocol: Protocol) -> u8 {
        protocol as u8
    }
}
