//! The chunks of a Property Exchange message (M2-101 §8.3, M2-103 §5.2): the
//! numbers that label them and the chunk itself.

use tutti_midi1::{U7, U14};
use tutti_ump::sysex7::first_non_seven_bit;
use tutti_units::Unit;

/// The most bytes a Header Data field holds, 16383: its length is a 14-bit value
/// (M2-101 §8.7, Table 33).
pub const PE_MAX_HEADER_LEN: usize = 0x3FFF;

/// The bytes of a Property Exchange message besides its Header Data, when it
/// has no Property Data: `F0`, the 13-byte preamble, the Request ID, the 2-byte
/// header length, the three 2-byte chunk and data counts, and `F7` (M2-101
/// Tables 33 and 34). A message with no Property Data is not chunked
/// (M2-101 §8.3.2), so a header fits the Receivable Maximum SysEx Message Size
/// less these.
pub const MESSAGE_OVERHEAD: usize = 1 + 13 + 1 + 2 + 6 + 1;

/// The most bytes the Property Data of one chunk holds, 16383: its length is a
/// 14-bit value (M2-101 Tables 33 to 35).
pub const PE_MAX_CHUNK_DATA_LEN: usize = 0x3FFF;

/// A Request ID: 0 to 127 (M2-103 §5.3). It ties the chunks of a message
/// together and a reply to its inquiry, and is unique among the
/// transactions between one Initiator and one Responder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a request id (0 to 127)", valid = |raw| raw <= 127))]
pub struct PeRequestId(u8);

/// The number of a chunk, or a count of chunks: 1 to 16383, since the
/// count starts from 1 and is a 14-bit value (M2-101 §8.3, Table 33).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a chunk number (1 to 16383)",
    valid = |raw| raw >= 1 && raw <= 0x3FFF
))]
pub struct ChunkNo(u16);

impl From<PeRequestId> for U7 {
    fn from(id: PeRequestId) -> Self {
        // The range is 0 to 127: nothing is masked off.
        U7::masked(id.get())
    }
}

impl From<ChunkNo> for U14 {
    fn from(number: ChunkNo) -> Self {
        // The range is 1 to 16383: nothing is masked off.
        U14::masked(number.get())
    }
}

/// A wire value of zero is no chunk number: chunks count from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a chunk number is at least 1")]
pub struct NoChunkZero;

impl TryFrom<U14> for ChunkNo {
    type Error = NoChunkZero;

    fn try_from(wire: U14) -> Result<Self, NoChunkZero> {
        Self::new(wire.get()).ok_or(NoChunkZero)
    }
}

impl ChunkNo {
    /// The largest chunk number, 16383.
    pub const MAX: u16 = U14::MAX.get();

    /// The first chunk.
    pub const FIRST: Self = Self::new(1).unwrap();

    /// The number after this one, or `None` past the 14-bit limit.
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        Self::new(self.get() + 1)
    }
}

/// The Number of Chunks in Message (M2-101 §8.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChunkTotal {
    /// The wire value 0: the sender does not know the count in advance, and
    /// the final chunk declares it.
    Unknown,
    /// The count.
    Known(ChunkNo),
}

impl From<U14> for ChunkTotal {
    /// The total a wire value names: 0 is [`Unknown`](Self::Unknown).
    fn from(wire: U14) -> Self {
        ChunkNo::try_from(wire).map_or(Self::Unknown, Self::Known)
    }
}

impl From<ChunkTotal> for U14 {
    fn from(total: ChunkTotal) -> Self {
        match total {
            ChunkTotal::Unknown => U14::MIN,
            ChunkTotal::Known(n) => n.into(),
        }
    }
}

/// The Number of This Chunk (M2-101 §8.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChunkPosition {
    /// The place of the chunk in the message, counting from 1.
    Number(ChunkNo),
    /// The wire value 0, on a final chunk: the sender cannot say whether the
    /// data it sent is complete or usable, so the message is abandoned.
    Abandoned,
}

impl From<U14> for ChunkPosition {
    /// The position a wire value names: 0 is [`Abandoned`](Self::Abandoned).
    fn from(wire: U14) -> Self {
        ChunkNo::try_from(wire).map_or(Self::Abandoned, Self::Number)
    }
}

impl From<ChunkPosition> for U14 {
    fn from(position: ChunkPosition) -> Self {
        match position {
            ChunkPosition::Abandoned => U14::MIN,
            ChunkPosition::Number(n) => n.into(),
        }
    }
}

/// A chunk that cannot be, or a message that cannot be split.
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum PeChunkError {
    /// Header Data in a chunk other than the first (M2-101 §8.3.1).
    #[error("only the first chunk carries Header Data")]
    HeaderNotInFirst,
    /// More Header Data than its 14-bit length holds.
    #[error("the header is {len} bytes and a chunk holds at most {PE_MAX_HEADER_LEN}")]
    HeaderTooLong {
        /// Its length.
        len: usize,
    },
    /// More Property Data than its 14-bit length holds.
    #[error("the data is {len} bytes and a chunk holds at most {PE_MAX_CHUNK_DATA_LEN}")]
    DataTooLong {
        /// Its length.
        len: usize,
    },
    /// A byte with its top bit set, which SysEx data cannot carry.
    #[error("byte {at} has its top bit set")]
    NotSevenBit {
        /// The offset of the byte in the field it is in.
        at: usize,
    },
    /// The bytes end before a field does, or run on after the last.
    #[error("the chunk's fields do not fill its bytes")]
    Length,
}

/// One SysEx message of a Property Exchange message: the fields from the
/// Request ID to the Property Data (M2-101 Tables 33 to 35).
///
/// Its fields are private: a chunk carries Header Data only in the first
/// (§8.3.1), and a field is at most 14 bits long, and each constructor holds both.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PeChunk {
    request_id: PeRequestId,
    total: ChunkTotal,
    position: ChunkPosition,
    header: Vec<u8>,
    header_len: U14,
    data: Vec<u8>,
    data_len: U14,
}

fn seven_bit(bytes: &[u8]) -> Result<(), PeChunkError> {
    match first_non_seven_bit(bytes) {
        Some(at) => Err(PeChunkError::NotSevenBit { at }),
        None => Ok(()),
    }
}

impl TryFrom<&[u8]> for PeChunk {
    type Error = PeChunkError;

    /// Reads the fields [`encode_fields`](Self::encode_fields) writes.
    ///
    /// # Errors
    ///
    /// [`PeChunkError::Length`] when the declared lengths do not fill `bytes`,
    /// and those of [`new`](Self::new), including for a Request ID or a count
    /// past 7 bits.
    fn try_from(bytes: &[u8]) -> Result<Self, PeChunkError> {
        let mut cursor = Cursor(bytes);
        let request_id = cursor.byte()?;
        let header_len = cursor.pair()?;
        let header = cursor.take(usize::from(header_len.get()))?.to_vec();
        let total = cursor.pair()?;
        let position = cursor.pair()?;
        let data_len = cursor.pair()?;
        let data = cursor.take(usize::from(data_len.get()))?.to_vec();
        if !cursor.0.is_empty() {
            return Err(PeChunkError::Length);
        }
        Self::new(
            PeRequestId::new(request_id).ok_or(PeChunkError::NotSevenBit { at: 0 })?,
            total.into(),
            position.into(),
            header,
            data,
        )
    }
}

impl PeChunk {
    /// A chunk.
    ///
    /// # Errors
    ///
    /// [`PeChunkError::HeaderNotInFirst`] for a `header` that is not empty
    /// unless `position` is chunk 1, [`PeChunkError::HeaderTooLong`] and
    /// [`PeChunkError::DataTooLong`] for a field past its 14-bit length, and
    /// [`PeChunkError::NotSevenBit`] for a byte with its top bit set.
    pub fn new(
        request_id: PeRequestId,
        total: ChunkTotal,
        position: ChunkPosition,
        header: Vec<u8>,
        data: Vec<u8>,
    ) -> Result<Self, PeChunkError> {
        if !header.is_empty() && position != ChunkPosition::Number(ChunkNo::FIRST) {
            return Err(PeChunkError::HeaderNotInFirst);
        }
        let header_len = U14::from_len(header.len())
            .filter(|len| usize::from(len.get()) <= PE_MAX_HEADER_LEN)
            .ok_or(PeChunkError::HeaderTooLong { len: header.len() })?;
        let data_len = U14::from_len(data.len())
            .filter(|len| usize::from(len.get()) <= PE_MAX_CHUNK_DATA_LEN)
            .ok_or(PeChunkError::DataTooLong { len: data.len() })?;
        seven_bit(&header)?;
        seven_bit(&data)?;
        Ok(Self {
            request_id,
            total,
            position,
            header,
            header_len,
            data,
            data_len,
        })
    }

    /// The Request ID.
    #[must_use]
    pub const fn request_id(&self) -> PeRequestId {
        self.request_id
    }

    /// The Number of Chunks in Message.
    #[must_use]
    pub const fn total(&self) -> ChunkTotal {
        self.total
    }

    /// The Number of This Chunk.
    #[must_use]
    pub const fn position(&self) -> ChunkPosition {
        self.position
    }

    /// The Header Data: empty unless this is chunk 1.
    #[must_use]
    pub fn header(&self) -> &[u8] {
        &self.header
    }

    /// The Property Data of this chunk.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The bytes of the whole SysEx message, `F0` and `F7` counted: what has to
    /// fit the Receivable Maximum SysEx Message Size.
    #[must_use]
    pub fn sysex_len(&self) -> usize {
        MESSAGE_OVERHEAD + self.header.len() + self.data.len()
    }

    /// The fields from the Request ID to the Property Data, as they follow the
    /// destination MUID.
    #[must_use]
    pub fn encode_fields(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.sysex_len() - MESSAGE_OVERHEAD + 9);
        out.push(self.request_id.get());
        out.extend(self.header_len.to_le7());
        out.extend(&self.header);
        out.extend(U14::from(self.total).to_le7());
        out.extend(U14::from(self.position).to_le7());
        out.extend(self.data_len.to_le7());
        out.extend(&self.data);
        out
    }
}

/// The unread bytes of a chunk.
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], PeChunkError> {
        if self.0.len() < n {
            return Err(PeChunkError::Length);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8, PeChunkError> {
        Ok(self.take(1)?[0])
    }

    /// A 14-bit value of two bytes, least significant first.
    fn pair(&mut self) -> Result<U14, PeChunkError> {
        let two = self.take(2)?;
        U14::from_le7([two[0], two[1]]).ok_or(PeChunkError::NotSevenBit { at: 0 })
    }
}

#[cfg(test)]
mod tests;
