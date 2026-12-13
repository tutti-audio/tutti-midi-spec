//! The packets of System Exclusive: the 7-bit packet of message type `0x3` (M2-104
//! section 7.7) and the 8-bit packet of message type `0x5` (section 7.8), with the
//! Stream ID and Stream count of System Exclusive 8 (sections 7.8 and 7.1.8).

use super::Sysex7Payload;
use crate::{Form, U7};

/// One System Exclusive (7-bit) packet: up to 6 data bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "(Form, u8, [U7; 6])", into = "(Form, u8, [U7; 6])")
)]
pub struct Sysex7Packet {
    status: Form,
    len: u8,
    bytes: [U7; 6],
}

/// Why the data is not a [`Sysex7Packet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Sysex7PacketError {
    /// More than 6 data bytes.
    #[error("a SysEx7 packet holds at most 6 bytes")]
    TooLong,
    /// A byte of 128 or more.
    #[error("a SysEx7 packet's bytes are 7-bit")]
    NotSevenBit,
}

/// More than 13 data bytes: the data is not a [`Sysex8Packet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a SysEx8 packet holds at most 13 bytes")]
pub struct Sysex8PacketTooLong;

/// Why the serialized fields of a SysEx7 or SysEx8 packet are refused.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SysexPacketError {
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
impl TryFrom<(Form, u8, [U7; 6])> for Sysex7Packet {
    type Error = SysexPacketError;

    fn try_from((status, len, bytes): (Form, u8, [U7; 6])) -> Result<Self, Self::Error> {
        if len > 6 {
            return Err(SysexPacketError::TooLong { max: 6 });
        }
        if bytes[usize::from(len)..].iter().any(|b| b.get() != 0) {
            return Err(SysexPacketError::NotZeroPadded);
        }
        Ok(Self { status, len, bytes })
    }
}

#[cfg(feature = "serde")]
impl From<Sysex7Packet> for (Form, u8, [U7; 6]) {
    fn from(packet: Sysex7Packet) -> Self {
        (packet.status, packet.len, packet.bytes)
    }
}

#[cfg(feature = "serde")]
impl TryFrom<(Form, Sysex8StreamId, u8, [u8; 13])> for Sysex8Packet {
    type Error = SysexPacketError;

    fn try_from(
        (status, stream_id, len, bytes): (Form, Sysex8StreamId, u8, [u8; 13]),
    ) -> Result<Self, Self::Error> {
        if len > 13 {
            return Err(SysexPacketError::TooLong { max: 13 });
        }
        if bytes[usize::from(len)..].iter().any(|&b| b != 0) {
            return Err(SysexPacketError::NotZeroPadded);
        }
        Ok(Self {
            status,
            stream_id,
            len,
            bytes,
        })
    }
}

#[cfg(feature = "serde")]
impl From<Sysex8Packet> for (Form, Sysex8StreamId, u8, [u8; 13]) {
    fn from(packet: Sysex8Packet) -> Self {
        (packet.status, packet.stream_id, packet.len, packet.bytes)
    }
}

impl Sysex7Packet {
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
    /// [`Sysex7PacketError::TooLong`] for more than 6 bytes and
    /// [`Sysex7PacketError::NotSevenBit`] for a byte of 128 or more.
    pub fn new(status: Form, data: &[u8]) -> Result<Self, Sysex7PacketError> {
        if data.len() > 6 {
            return Err(Sysex7PacketError::TooLong);
        }
        let mut bytes = [U7::default(); 6];
        for (slot, &b) in bytes.iter_mut().zip(data) {
            *slot = U7::new(b).ok_or(Sysex7PacketError::NotSevenBit)?;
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
    /// use tutti_ump::sysex::{Sysex7Packet, Sysex7Payload};
    ///
    /// let packet = Sysex7Packet::new(Form::Complete, &[0x7E, 0x7F, 0x0D]).unwrap();
    /// assert_eq!(packet.payload(), Sysex7Payload::of(&[0x7E, 0x7F, 0x0D]));
    /// ```
    #[must_use]
    pub fn payload(&self) -> Sysex7Payload<'_> {
        Sysex7Payload::of_packet(self)
    }
}

/// One System Exclusive 8 packet: a stream id and up to 13 data bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(
        try_from = "(Form, Sysex8StreamId, u8, [u8; 13])",
        into = "(Form, Sysex8StreamId, u8, [u8; 13])"
    )
)]
pub struct Sysex8Packet {
    status: Form,
    stream_id: Sysex8StreamId,
    len: u8,
    bytes: [u8; 13],
}

impl Sysex8Packet {
    /// The packet of the first 13 (or fewer) of `payload`, and the bytes after
    /// them.
    pub(crate) fn take(started: bool, stream_id: Sysex8StreamId, payload: &[u8]) -> (Self, &[u8]) {
        let (chunk, rest) = payload.split_at(payload.len().min(13));
        let mut bytes = [0; 13];
        bytes[..chunk.len()].copy_from_slice(chunk);
        let packet = Self {
            status: Form::of_run(started, !rest.is_empty()),
            stream_id,
            len: chunk.len() as u8,
            bytes,
        };
        (packet, rest)
    }

    /// The packet of `status`, `stream_id` and `data`.
    ///
    /// # Errors
    ///
    /// [`Sysex8PacketTooLong`] for more than 13 data bytes.
    pub fn new(
        status: Form,
        stream_id: Sysex8StreamId,
        data: &[u8],
    ) -> Result<Self, Sysex8PacketTooLong> {
        if data.len() > 13 {
            return Err(Sysex8PacketTooLong);
        }
        let mut bytes = [0; 13];
        bytes[..data.len()].copy_from_slice(data);
        Ok(Self {
            status,
            stream_id,
            len: data.len() as u8,
            bytes,
        })
    }

    /// The packet's role.
    #[must_use]
    pub const fn status(&self) -> Form {
        self.status
    }

    /// The stream id.
    #[must_use]
    pub const fn stream_id(&self) -> Sysex8StreamId {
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
/// ([`Sysex8StreamCount`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Sysex8StreamId(u8);

impl Sysex8StreamId {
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

impl From<Sysex8StreamId> for u8 {
    fn from(id: Sysex8StreamId) -> Self {
        id.0
    }
}

/// How many simultaneous SysEx 8 streams a Function Block takes (`Max Number
/// of SysEx 8 Streams`, M2-104 §7.1.8): the whole byte, where `0` is no
/// System Exclusive 8 at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Sysex8StreamCount(u8);

impl Sysex8StreamCount {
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

impl From<Sysex8StreamCount> for u8 {
    fn from(count: Sysex8StreamCount) -> Self {
        count.0
    }
}
