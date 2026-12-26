//! The addresses and the header of a MIDI-CI message (M2-101 §3.3, §5.2).

use crate::message::{MESSAGE_FORMAT_VERSION, encode_preamble};
use tutti_midi1::U7;
use tutti_midi1::data_types::U28;
use tutti_ump::function_block::MidiCiVersion;
use tutti_units::Unit;

mod device_id;

pub use device_id::{DeviceId, DeviceIdError};

/// A device's address: a random 28-bit number it gives itself (M2-101 §3.3).
///
/// A MUID can never be the reserved range `0x0FFF_FF00` to `0x0FFF_FFFE`, nor `0x0FFF_FFFF`, which
/// means everybody. That one is [`Destination::Broadcast`]. On the wire it is four 7-bit bytes,
/// lowest first. Draw it from your system's random source: this type only checks it.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
///
/// let me = Muid::new(0x0012_3456).unwrap();
/// assert_eq!(Muid::from_le_bytes(me.to_le_bytes()), Some(me));
/// assert!(Muid::new(0x0FFF_FFFF).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a MUID (past 28 bits, reserved, or broadcast)",
    valid = |raw| raw < 0x0FFF_FF00
))]
pub struct Muid(u32);

impl Muid {
    /// The broadcast value, `0x0FFF_FFFF` (M2-101 §3.3.3).
    pub(crate) const BROADCAST_RAW: u32 = U28::MAX.get();

    /// Creates a MUID from the low 28 bits of `word`.
    ///
    /// Returns `None` if the result is a reserved value or the broadcast MUID; draw
    /// another random word and try again. Use a good random source (M2-101 Appendix A.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::Muid;
    ///
    /// // Only the low 28 bits count.
    /// assert_eq!(Muid::from_entropy(0xF000_0001), Muid::from_entropy(1));
    /// assert!(Muid::from_entropy(1).is_some());
    /// // The broadcast MUID and the reserved range are refused.
    /// assert_eq!(Muid::from_entropy(0x0FFF_FFFF), None);
    /// assert_eq!(Muid::from_entropy(0x0FFF_FF00), None);
    /// ```
    #[must_use]
    pub const fn from_entropy(word: u32) -> Option<Self> {
        Self::new(word & U28::MAX.get())
    }

    /// Returns the four 7-bit bytes, lowest first.
    ///
    /// See the [`Muid`] example.
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 4] {
        // The range holds 28 bits, so nothing is masked off.
        U28::masked(self.get()).to_le_bytes()
    }

    /// Returns the MUID of four 7-bit bytes, lowest first.
    ///
    /// Returns `None` for a byte of 128 or more, a reserved value or the broadcast value.
    ///
    /// See the [`Muid`] example.
    #[must_use]
    pub fn from_le_bytes(b: [u8; 4]) -> Option<Self> {
        Self::new(U28::from_le_bytes(b)?.get())
    }
}

/// Who a message is for: one device, or all of them (M2-101 §3.3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    /// Every device (MUID `0x0FFF_FFFF`).
    Broadcast,
    /// One device.
    Muid(Muid),
}

impl Destination {
    pub(crate) fn to_le_bytes(self) -> [u8; 4] {
        match self {
            Destination::Broadcast => U28::MAX.to_le_bytes(),
            Destination::Muid(muid) => muid.to_le_bytes(),
        }
    }

    pub(crate) fn from_le_bytes(b: [u8; 4]) -> Option<Self> {
        let raw = U28::from_le_bytes(b)?.get();
        if raw == Muid::BROADCAST_RAW {
            Some(Destination::Broadcast)
        } else {
            Muid::new(raw).map(Destination::Muid)
        }
    }
}

// M2-101 §3.3.3 limits the Broadcast MUID to Discovery, Invalidate MUID, the Profile Added,
// Removed, Enabled and Disabled Reports, and Profile Specific Data. A broadcast message variant
// has no destination field, and every other one has a `Muid`.
/// The fields every message starts with: which address, which version, and who sent it (M2-101
/// §3.3, §5.2.1).
///
/// The kind of message and the destination are not here: the message type says both.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::header::{DeviceId, Header};
///
/// let header = Header::new(Muid::new(0x42).unwrap());
/// assert_eq!(header.device_id, DeviceId::FunctionBlock);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Header {
    /// Which address: a Channel, the Group or the Function Block.
    pub device_id: DeviceId,
    /// The message version, normally [`MESSAGE_FORMAT_VERSION`].
    pub message_format_version: MidiCiVersion,
    /// The sender's MUID.
    pub source: Muid,
}

impl Header {
    /// Creates a header from `source` to the whole Function Block at [`MESSAGE_FORMAT_VERSION`],
    /// the usual one for a question and its answer (M2-101 §5.2.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci::header::Header;
    /// use tutti_midi_ci::message::MESSAGE_FORMAT_VERSION;
    ///
    /// let header = Header::new(Muid::new(0x1234).unwrap());
    /// assert_eq!(header.message_format_version, MESSAGE_FORMAT_VERSION);
    /// ```
    #[must_use]
    pub const fn new(source: Muid) -> Self {
        Self {
            device_id: DeviceId::FunctionBlock,
            message_format_version: MESSAGE_FORMAT_VERSION,
            source,
        }
    }

    /// Append the preamble bytes to `out`, stamping the given `sub_id2` and
    /// `destination`.
    pub(crate) fn encode(&self, sub_id2: U7, destination: Destination, out: &mut impl Extend<u8>) {
        encode_preamble(
            self.device_id,
            sub_id2,
            self.message_format_version,
            self.source.to_le_bytes(),
            destination,
            out,
        );
    }
}
