//! The MUID, the Destination and the header of a MIDI-CI message (M2-101 §3.3, §5.2).

use crate::message::{MESSAGE_FORMAT_VERSION, encode_preamble};
use tutti_midi1::U7;
use tutti_midi1::data_types::U28;
use tutti_ump::function_block::MidiCiVersion;
use tutti_units::Unit;

mod device_id;

pub use device_id::{DeviceId, DeviceIdError};

/// A 28-bit **MIDI Unique Identifier** (M2-101 §3.3): the random address a CI
/// device gives itself. Four 7-bit bytes, least significant first, on the wire.
///
/// It holds a MUID a device can *own*: the reserved range `0x0FFF_FF00` to
/// `0x0FFF_FFFE` and the broadcast
/// value `0x0FFF_FFFF` are refused. The broadcast
/// address is a [`Destination`], not a `Muid`. A MUID is drawn from an OS random
/// source by whoever owns the device; this type only checks one.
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

    /// The four 7-bit data bytes, least significant first.
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 4] {
        // The range holds 28 bits, so nothing is masked off.
        U28::masked(self.get()).to_le_bytes()
    }

    /// The MUID of four 7-bit data bytes, least significant first, or `None` for a byte
    /// with its top bit set, a reserved value or the broadcast value.
    #[must_use]
    pub fn from_le_bytes(b: [u8; 4]) -> Option<Self> {
        Self::new(U28::from_le_bytes(b)?.get())
    }
}

/// Who a CI message is for: one device, or all of them (M2-101 §3.3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    /// The broadcast MUID, `0x0FFF_FFFF`.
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

/// The fixed MIDI-CI preamble shared by every message (M2-101 §3.3 and §5.2.1):
/// the Device ID, the CI version and the sender's MUID. The sub-ID#2 (message
/// type) is **not** stored here: the [`message::Message`](crate::message::Message) variant determines it, and so
/// it determines the destination MUID too, which is why neither is a field.
///
/// M2-101 §3.3.3 limits the Broadcast MUID to Discovery, Invalidate MUID,
/// the Profile Added, Removed, Enabled and Disabled Reports, and Profile
/// Specific Data. Discovery and Invalidate MUID are defined with the Broadcast
/// MUID as destination (Tables 6 and 12); Discovery Reply, ACK and NAK are not
/// on the list, so they go to one device. A [`message::Message`](crate::message::Message) holds exactly that
/// and no other: a variant that is broadcast has no destination field, and one
/// that is not has a [`Muid`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Header {
    /// The Device ID: a Channel, the Group, or the Function Block.
    pub device_id: DeviceId,
    /// CI message version (normally [`MESSAGE_FORMAT_VERSION`]).
    pub message_format_version: MidiCiVersion,
    /// MUID of the sender.
    pub source: Muid,
}

impl Header {
    /// Creates a header from `source` to the whole Function Block, at [`MESSAGE_FORMAT_VERSION`]:
    /// the default of an inquiry and its reply (M2-101 §5.2.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::header::{DeviceId, Header};
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci::message::MESSAGE_FORMAT_VERSION;
    ///
    /// let header = Header::new(Muid::new(0x1234).unwrap());
    /// assert_eq!(header.device_id, DeviceId::FunctionBlock);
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
