//! The fields of a Mixed Data Set chunk header (M2-104 section 7.9).

use core::num::NonZeroU16;

use tutti_units::Unit;

use super::MfrId;
use tutti_midi1::data_types::U4;

/// The bytes of a Mixed Data Set UMP: a chunk's header is one UMP.
const UMP_BYTES: u16 = 16;
/// The data bytes one payload UMP carries: the UMP less its two prefix bytes
/// (message type, Group, status and MDS id).
pub(crate) const PAYLOAD_BYTES: usize = 14;

/// The size in bytes of a chunk that carries `len` data bytes: its header, and
/// each payload UMP's two prefix bytes with its data.
const fn chunk_bytes(len: usize) -> usize {
    UMP_BYTES as usize + len + 2 * len.div_ceil(PAYLOAD_BYTES)
}
/// The most payload UMPs one chunk holds: its size, header included, is a
/// 16-bit field.
const MAX_UMPS: u16 = (u16::MAX - UMP_BYTES) / UMP_BYTES;

/// The size of a Mixed Data Set chunk in bytes, header included
/// (section 7.9, "Number of Valid Bytes in this Message Chunk").
///
/// A chunk is a 16-byte header followed by payload packets of 16 bytes each, of which 14
/// carry data; the last packet is padded. The size counts the bytes of all those packets,
/// the two prefix bytes of every payload packet included. The smallest size is 16, a
/// header with no payload, and a size that ends one byte into a payload packet's prefix
/// ([`new`](Self::new) refuses `16 + 16n + 1`) has no data to carry.
///
/// ```
/// use tutti_ump::mixed_data_set::ValidBytes;
///
/// let size = ValidBytes::from_data_len(30).unwrap();
/// assert_eq!(size.get(), 16 + 2 * 16 + 4);
/// assert_eq!((size.payload_umps(), size.data_len()), (3, 30));
/// assert_eq!(ValidBytes::new(15), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a Mixed Data Set chunk size: at least 16, and not one byte into a payload UMP",
    valid = |raw| raw >= UMP_BYTES && (raw - UMP_BYTES) % UMP_BYTES != 1
))]
/// The size of one Mixed Data Set chunk in bytes, its header included.
///
/// The header is 16 bytes. Each payload packet after it is 16 bytes too, of which 14 are data.
/// The size counts all of them, including the two non-data bytes of each payload packet; the
/// last packet is padded.
///
/// The smallest size is 16, a header alone. A size that ends one byte into a payload packet
/// (`16 + 16n + 1`) is refused.
///
/// M2-104 section 7.9, "Number of Valid Bytes in this Message Chunk".
///
/// # Examples
///
/// ```
/// use tutti_ump::mixed_data_set::ValidBytes;
///
/// // 30 bytes of data take three payload packets.
/// let size = ValidBytes::from_data_len(30).unwrap();
/// assert_eq!(size.get(), 16 + 2 * 16 + 4);
/// assert_eq!((size.payload_umps(), size.data_len()), (3, 30));
/// assert_eq!(ValidBytes::new(15), None);
/// ```
pub struct ValidBytes(u16);

impl ValidBytes {
    /// The size of a chunk with a header and no payload: 16 bytes.
    pub const HEADER_ONLY: Self = Self(UMP_BYTES);

    /// Returns the size of a chunk carrying `len` data bytes.
    ///
    /// Returns `None` if that size does not fit 16 bits.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::mixed_data_set::ValidBytes;
    ///
    /// assert_eq!(ValidBytes::from_data_len(0), Some(ValidBytes::HEADER_ONLY));
    /// assert_eq!(ValidBytes::from_data_len(100_000), None);
    /// ```
    #[must_use]
    pub const fn from_data_len(len: usize) -> Option<Self> {
        let bytes = chunk_bytes(len);
        if bytes > u16::MAX as usize {
            None
        } else {
            Some(Self(bytes as u16))
        }
    }

    /// Returns how many payload packets follow the header.
    ///
    /// # Examples
    ///
    /// See [`ValidBytes`].
    #[must_use]
    pub const fn payload_umps(self) -> u16 {
        (self.0 - UMP_BYTES).div_ceil(UMP_BYTES)
    }

    /// Returns how many data bytes those payload packets carry. The rest of the last is padding.
    ///
    /// # Examples
    ///
    /// See [`ValidBytes`].
    #[must_use]
    pub const fn data_len(self) -> u16 {
        self.0 - UMP_BYTES - 2 * self.payload_umps()
    }
}

/// How many payload UMPs a chunk of [`Packets`](crate::mixed_data_set::Packets) holds (`1..=4094`):
/// the most a 16-bit chunk size reaches.
///
/// M2-104 section 7.9 (Number of Valid Bytes in this Message Chunk).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "within 1..=4094",
    valid = |raw| raw >= 1 && raw <= MAX_UMPS
))]
/// The most payload packets one chunk may hold when writing: 1 to 4094.
///
/// 4094 is the most a 16-bit chunk size reaches. You pass it to
/// [`Message::packets`](crate::mixed_data_set::Message::packets).
///
/// M2-104 section 7.9.
///
/// # Examples
///
/// ```
/// use tutti_ump::mixed_data_set::ChunkUmps;
///
/// assert!(ChunkUmps::new(4094).is_some());
/// assert!(ChunkUmps::new(0).is_none() && ChunkUmps::new(4095).is_none());
/// ```
pub struct ChunkUmps(u16);

impl ChunkUmps {
    /// The most data bytes such a chunk carries.
    pub(crate) const fn data_len(self) -> usize {
        self.0 as usize * PAYLOAD_BYTES
    }

    /// The first chunk of `data`: its bytes (at most [`data_len`](Self::data_len)),
    /// its size and the bytes after it. A chunk of at most 4094 payload UMPs
    /// is at most `16 + 16 * 4094` bytes, which fits 16 bits.
    pub(crate) fn take(self, data: &[u8]) -> (&[u8], ValidBytes, &[u8]) {
        let (chunk, rest) = data.split_at(data.len().min(self.data_len()));
        let size = ValidBytes(chunk_bytes(chunk.len()) as u16);
        (chunk, size, rest)
    }
}

/// The first packet of a Mixed Data Set chunk.
///
/// It names the set and its sender's purpose, and says how many payload packets follow
/// ([`ValidBytes::payload_umps`]).
///
/// M2-104 section 7.9.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Header {
    /// Which of the Group's 16 sets this chunk belongs to.
    pub mds_id: U4,
    /// The size of this chunk in bytes, header included.
    pub number_of_valid_bytes: ValidBytes,
    /// How many chunks the set has. `None` means not yet known, as when data is streamed.
    ///
    /// The last chunk then gives its own number as the total. `None` is zero on the wire.
    pub chunks: Option<NonZeroU16>,
    /// This chunk's number, counted from 1.
    ///
    /// `None`, zero on the wire, ends a set whose data the sender cannot vouch for (M2-104 section
    /// 7.9.1).
    pub number_of_this_chunk: Option<NonZeroU16>,
    /// Whose set this is (M2-104 sections 7.9 and 7.10).
    ///
    /// With a Universal System Exclusive id, the MIDI Association and AMEI define the three fields
    /// below. With a manufacturer's own id, that manufacturer does.
    pub manufacturer_id: MfrId,
    /// Which device it is for; `0xFFFF` calls every device.
    pub device_id: u16,
    /// Sub ID #1.
    pub sub_id_1: u16,
    /// Sub ID #2.
    pub sub_id_2: u16,
}

/// A data packet of a Mixed Data Set chunk: 14 bytes, padded with zeros.
///
/// M2-104 section 7.9.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Payload {
    /// The set these bytes belong to.
    pub mds_id: U4,
    /// The data.
    pub bytes: [u8; 14],
}

/// A Mixed Data Set packet: a chunk header or a piece of its data.
///
/// M2-104 section 7.9 (message type `0x5`, status `0x8` or `0x9`).
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::data_types::U4;
/// use tutti_ump::mixed_data_set::{Packet, Payload};
///
/// let payload = Payload { mds_id: U4::new(2).unwrap(), bytes: [9; 14] };
/// assert_eq!(Packet::from(payload), Packet::Payload(payload));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Packet {
    /// A chunk header.
    Header(Header),
    /// A payload packet.
    Payload(Payload),
}

impl From<Header> for Packet {
    fn from(header: Header) -> Self {
        Self::Header(header)
    }
}

impl From<Payload> for Packet {
    fn from(payload: Payload) -> Self {
        Self::Payload(payload)
    }
}
