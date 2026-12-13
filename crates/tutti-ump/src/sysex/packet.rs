//! The packets of System Exclusive: the 7-bit packet of message type `0x3` (M2-104
//! section 7.7) and the 8-bit packet of message type `0x5` (section 7.8), with the
//! Stream ID and Stream count of System Exclusive 8 (sections 7.8 and 7.1.8).

use super::SysEx7Payload;
use crate::{Form, U7};

/// One System Exclusive (7-bit) packet: up to 6 data bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "(Form, u8, [U7; 6])", into = "(Form, u8, [U7; 6])")
)]
pub struct SysEx7Packet {
    status: Form,
    len: u8,
    bytes: [U7; 6],
}

/// Why the data is not a [`SysEx7Packet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SysEx7PacketError {
    /// More than 6 data bytes.
    #[error("a SysEx7 packet holds at most 6 bytes")]
    TooLong,
    /// A byte of 128 or more.
    #[error("a SysEx7 packet's bytes are 7-bit")]
    NotSevenBit,
}

/// More than 13 data bytes: the data is not a [`SysEx8Packet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a SysEx8 packet holds at most 13 bytes")]
pub struct SysEx8PacketTooLong;

/// Why the serialized fields of a SysEx7 or SysEx8 packet are refused.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SysExPacketError {
    /// The length is above the packet's capacity of `max` bytes.
    #[error("a SysEx packet of this kind holds at most {max} bytes")]
    TooLong {
        /// The most bytes the packet holds.
        max: u8,
    },
    /// A byte past the length is not zero.
    #[error("a SysEx packet's bytes past its length are zero")]
    NotZeroPadded,
}

// The serde form of a packet is its fields as stored; a length above the
// packet's capacity is refused on the way in.
#[cfg(feature = "serde")]
impl TryFrom<(Form, u8, [U7; 6])> for SysEx7Packet {
    type Error = SysExPacketError;

    fn try_from((status, len, bytes): (Form, u8, [U7; 6])) -> Result<Self, Self::Error> {
        if len > 6 {
            return Err(SysExPacketError::TooLong { max: 6 });
        }
        if bytes[usize::from(len)..].iter().any(|b| b.get() != 0) {
            return Err(SysExPacketError::NotZeroPadded);
        }
        Ok(Self { status, len, bytes })
    }
}

#[cfg(feature = "serde")]
impl From<SysEx7Packet> for (Form, u8, [U7; 6]) {
    fn from(packet: SysEx7Packet) -> Self {
        (packet.status, packet.len, packet.bytes)
    }
}

#[cfg(feature = "serde")]
impl TryFrom<(Form, SysEx8StreamId, u8, [u8; 13])> for SysEx8Packet {
    type Error = SysExPacketError;

    fn try_from(
        (status, stream_id, len, bytes): (Form, SysEx8StreamId, u8, [u8; 13]),
    ) -> Result<Self, Self::Error> {
        if len == ABORT_LEN && status == Form::End && bytes.iter().all(|&b| b == 0) {
            return Ok(Self::abort(stream_id));
        }
        if len > 13 {
            return Err(SysExPacketError::TooLong { max: 13 });
        }
        if bytes[usize::from(len)..].iter().any(|&b| b != 0) {
            return Err(SysExPacketError::NotZeroPadded);
        }
        Ok(Self {
            status,
            stream_id,
            len,
            abort: false,
            bytes,
        })
    }
}

#[cfg(feature = "serde")]
impl From<SysEx8Packet> for (Form, SysEx8StreamId, u8, [u8; 13]) {
    fn from(packet: SysEx8Packet) -> Self {
        let len = if packet.abort { ABORT_LEN } else { packet.len };
        (packet.status, packet.stream_id, len, packet.bytes)
    }
}

impl SysEx7Packet {
    /// The packet of `status` and up to six bytes of `data` (the rest of a
    /// longer slice is not read).
    pub(crate) fn of_chunk(status: Form, data: &[U7]) -> Self {
        let chunk = &data[..data.len().min(6)];
        let mut bytes = [U7::default(); 6];
        bytes[..chunk.len()].copy_from_slice(chunk);
        Self {
            status,
            len: chunk.len() as u8,
            bytes,
        }
    }

    /// The packet of `status` and `data`.
    ///
    /// # Errors
    ///
    /// [`SysEx7PacketError::TooLong`] for more than 6 bytes and
    /// [`SysEx7PacketError::NotSevenBit`] for a byte of 128 or more.
    pub fn new(status: Form, data: &[u8]) -> Result<Self, SysEx7PacketError> {
        if data.len() > 6 {
            return Err(SysEx7PacketError::TooLong);
        }
        let mut bytes = [U7::default(); 6];
        for (slot, &b) in bytes.iter_mut().zip(data) {
            *slot = U7::new(b).ok_or(SysEx7PacketError::NotSevenBit)?;
        }
        Ok(Self {
            status,
            len: data.len() as u8,
            bytes,
        })
    }

    /// The packet's role.
    #[must_use]
    pub const fn status(&self) -> Form {
        self.status
    }

    /// The valid data bytes, each below 128.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        bytemuck::cast_slice(self.bytes.split_at(self.len as usize).0)
    }

    /// The data bytes as a payload: of a `Complete` or `Start` packet, the head
    /// of the message's payload, which a reader of the message's first bytes
    /// (a Universal SysEx header, a MIDI-CI sub-ID) takes without a check, the
    /// packet holding only 7-bit values.
    ///
    /// ```
    /// use tutti_ump::Form;
    /// use tutti_ump::sysex::{SysEx7Packet, SysEx7Payload};
    ///
    /// let packet = SysEx7Packet::new(Form::Complete, &[0x7E, 0x7F, 0x0D]).unwrap();
    /// assert_eq!(packet.payload(), SysEx7Payload::of(&[0x7E, 0x7F, 0x0D]));
    /// ```
    #[must_use]
    pub fn payload(&self) -> SysEx7Payload<'_> {
        SysEx7Payload::of_packet(self)
    }
}

/// One System Exclusive 8 packet: a stream id and up to 13 data bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(
        try_from = "(Form, SysEx8StreamId, u8, [u8; 13])",
        into = "(Form, SysEx8StreamId, u8, [u8; 13])"
    )
)]
pub struct SysEx8Packet {
    status: Form,
    stream_id: SysEx8StreamId,
    len: u8,
    abort: bool,
    bytes: [u8; 13],
}

/// The `# of bytes` of an abort `End` (§7.8.1), which the serialized form
/// keeps as the length.
#[cfg(feature = "serde")]
const ABORT_LEN: u8 = 0xF;

impl SysEx8Packet {
    /// The packet of the first 13 (or fewer) of `payload`, and the bytes after
    /// them.
    pub(crate) fn take(started: bool, stream_id: SysEx8StreamId, payload: &[u8]) -> (Self, &[u8]) {
        let (chunk, rest) = payload.split_at(payload.len().min(13));
        let mut bytes = [0; 13];
        bytes[..chunk.len()].copy_from_slice(chunk);
        let packet = Self {
            status: Form::of_run(started, !rest.is_empty()),
            stream_id,
            len: chunk.len() as u8,
            abort: false,
            bytes,
        };
        (packet, rest)
    }

    /// The packet of `status`, `stream_id` and `data`.
    ///
    /// # Errors
    ///
    /// [`SysEx8PacketTooLong`] for more than 13 data bytes.
    pub fn new(
        status: Form,
        stream_id: SysEx8StreamId,
        data: &[u8],
    ) -> Result<Self, SysEx8PacketTooLong> {
        if data.len() > 13 {
            return Err(SysEx8PacketTooLong);
        }
        let mut bytes = [0; 13];
        bytes[..data.len()].copy_from_slice(data);
        Ok(Self {
            status,
            stream_id,
            len: data.len() as u8,
            abort: false,
            bytes,
        })
    }

    /// The abort of `stream_id`'s message (§7.8.1): an `End` with `# of
    /// bytes` `0xF` and all data bytes zero.
    #[must_use]
    pub const fn abort(stream_id: SysEx8StreamId) -> Self {
        Self {
            status: Form::End,
            stream_id,
            len: 0,
            abort: true,
            bytes: [0; 13],
        }
    }

    /// Whether this is the abort of its stream's message (§7.8.1).
    #[must_use]
    pub const fn is_abort(&self) -> bool {
        self.abort
    }

    /// The packet's role.
    #[must_use]
    pub const fn status(&self) -> Form {
        self.status
    }

    /// The stream id.
    #[must_use]
    pub const fn stream_id(&self) -> SysEx8StreamId {
        self.stream_id
    }

    /// The valid data bytes, after the stream id.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.bytes.split_at(self.len as usize).0
    }
}

/// A SysEx 8 Stream ID (M2-104 §7.8): the whole byte, `0` to `255`, so every
/// `u8` is one. A receiver of `N` streams takes `0` to `N - 1`
/// ([`SysEx8StreamCount`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct SysEx8StreamId(u8);

impl SysEx8StreamId {
    /// The Stream ID `raw`.
    #[inline]
    #[must_use]
    pub const fn new(raw: u8) -> Self {
        Self(raw)
    }

    /// The Stream ID byte.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl From<SysEx8StreamId> for u8 {
    fn from(id: SysEx8StreamId) -> Self {
        id.0
    }
}

/// How many simultaneous SysEx 8 streams a Function Block takes (`Max Number
/// of SysEx 8 Streams`, M2-104 §7.1.8): the whole byte, where `0` is no
/// System Exclusive 8 at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct SysEx8StreamCount(u8);

impl SysEx8StreamCount {
    /// The count `raw`.
    #[inline]
    #[must_use]
    pub const fn new(raw: u8) -> Self {
        Self(raw)
    }

    /// The count byte.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl From<SysEx8StreamCount> for u8 {
    fn from(count: SysEx8StreamCount) -> Self {
        count.0
    }
}
