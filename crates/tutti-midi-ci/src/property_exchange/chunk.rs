//! The chunks of a Property Exchange message (M2-101 §8.3, M2-103 §5.2): the
//! numbers that label them and the chunk itself.

use alloc::vec::Vec;
use tutti_midi1::data_format::first_non_seven_bit;
use tutti_midi1::{U7, U14};
use tutti_units::Unit;

/// The most bytes a Header Data field holds, 16383: its length is a 14-bit value
/// (M2-101 §8.7, Table 33).
pub const MAX_HEADER_DATA_LEN: usize = 0x3FFF;

/// The size in bytes of a Property Exchange message without its Header Data or Property
/// Data: `F0` (1), the preamble (13), the Request ID (1), the Header Data length (2), the
/// three 2-byte counts, namely the number of chunks, the number of this chunk and the
/// Property Data length (6), and `F7` (1) (M2-101 Tables 33 and 34). A message with no
/// Property Data is not chunked (M2-101 §8.3.2), so its Header Data fits when it is at most
/// the Receivable Maximum SysEx Message Size less this constant.
pub const MESSAGE_OVERHEAD: usize = 1 + 13 + 1 + 2 + 6 + 1;

/// The most bytes the Property Data of one chunk holds, 16383: its length is a
/// 14-bit value (M2-101 Tables 33 to 35).
pub const MAX_PROPERTY_DATA_LEN: usize = 0x3FFF;

/// A Request ID: 0 to 127 (M2-103 §5.3). It ties the chunks of a message
/// together and a reply to its inquiry, and is unique among the
/// transactions between one Initiator and one Responder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a request id (0 to 127)", valid = |raw| raw < RequestId::COUNT))]
pub struct RequestId(u8);

impl RequestId {
    /// How many Request IDs there are, 128.
    pub const COUNT: u8 = 128;
}

/// The position of a chunk in a Property Exchange message, counting from 1, or the total
/// number of chunks: 1 to 16383, since it is a 14-bit value that starts from 1 (M2-101 §8.3,
/// Table 33).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a chunk number (1 to 16383)",
    valid = |raw| raw >= 1 && raw <= 0x3FFF
))]
pub struct ChunkNumber(u16);

impl From<RequestId> for U7 {
    fn from(id: RequestId) -> Self {
        // The range is 0 to 127: nothing is masked off.
        U7::masked(id.get())
    }
}

impl From<ChunkNumber> for U14 {
    fn from(number: ChunkNumber) -> Self {
        // The range is 1 to 16383: nothing is masked off.
        U14::masked(number.get())
    }
}

/// A wire value of zero is no chunk number: chunks count from 1.
///
/// See M2-101 §8.3 (Number of This Chunk).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a chunk number is at least 1")]
pub struct ChunkNumberError;

impl TryFrom<U14> for ChunkNumber {
    type Error = ChunkNumberError;

    fn try_from(wire: U14) -> Result<Self, ChunkNumberError> {
        Self::new(wire.get()).ok_or(ChunkNumberError)
    }
}

impl ChunkNumber {
    /// The largest chunk number, 16383.
    pub const MAX: u16 = U14::MAX.get();

    /// The first chunk.
    pub const FIRST: Self = Self::new(1).unwrap();

    /// The Number of Chunks in Message (M2-101 §8.3) a wire value names: `None` for 0, where the
    /// sender does not know the count in advance and the final chunk declares it.
    #[must_use]
    pub fn total_from_wire(wire: U14) -> Option<Self> {
        Self::try_from(wire).ok()
    }

    /// The wire value of a Number of Chunks in Message: 0 for `None`.
    #[must_use]
    pub fn total_to_wire(total: Option<Self>) -> U14 {
        total.map_or(U14::MIN, U14::from)
    }

    /// The number after this one, or `None` past the 14-bit limit.
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        Self::new(self.get() + 1)
    }
}

/// The Number of This Chunk (M2-101 §8.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumberOfThisChunk {
    /// The place of the chunk in the message, counting from 1.
    Number(ChunkNumber),
    /// The wire value 0, on a final chunk: the sender cannot say whether the
    /// data it sent is complete or usable, so the message is abandoned.
    Unknown,
}

impl From<U14> for NumberOfThisChunk {
    /// The position a wire value names: 0 is [`Unknown`](Self::Unknown).
    fn from(wire: U14) -> Self {
        ChunkNumber::try_from(wire).map_or(Self::Unknown, Self::Number)
    }
}

impl From<NumberOfThisChunk> for U14 {
    fn from(position: NumberOfThisChunk) -> Self {
        match position {
            NumberOfThisChunk::Unknown => U14::MIN,
            NumberOfThisChunk::Number(n) => n.into(),
        }
    }
}

/// A chunk that cannot be, or a message that cannot be split.
///
/// See M2-101 §8.3 and §8.3.1 (Header Data in First Chunk Only).
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ChunkError {
    /// Header Data in a chunk other than the first (M2-101 §8.3.1).
    #[error("only the first chunk carries Header Data")]
    HeaderDataNotInFirstChunk,
    /// More Header Data than its 14-bit length holds.
    #[error("the header is {len} bytes and a chunk holds at most {MAX_HEADER_DATA_LEN}")]
    HeaderTooLong {
        /// Its length.
        len: usize,
    },
    /// More Property Data than its 14-bit length holds.
    #[error("the data is {len} bytes and a chunk holds at most {MAX_PROPERTY_DATA_LEN}")]
    DataTooLong {
        /// Its length.
        len: usize,
    },
    /// A byte with its top bit set, which SysEx data cannot carry.
    #[error("byte {offset} has its top bit set")]
    NotSevenBit {
        /// The offset of the byte in the field it is in.
        offset: usize,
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
pub struct Chunk {
    request_id: RequestId,
    total: Option<ChunkNumber>,
    position: NumberOfThisChunk,
    header: Vec<u8>,
    header_len: U14,
    data: Vec<u8>,
    data_len: U14,
}

fn seven_bit(bytes: &[u8]) -> Result<(), ChunkError> {
    match first_non_seven_bit(bytes) {
        Some(at) => Err(ChunkError::NotSevenBit { offset: at }),
        None => Ok(()),
    }
}

impl TryFrom<&[u8]> for Chunk {
    type Error = ChunkError;

    /// Reads the fields [`encode_fields`](Self::encode_fields) writes.
    ///
    /// # Errors
    ///
    /// [`ChunkError::Length`] when the declared lengths do not fill `bytes`,
    /// and those of [`new`](Self::new), including for a Request ID or a count
    /// past 7 bits.
    fn try_from(bytes: &[u8]) -> Result<Self, ChunkError> {
        let mut cursor = Cursor(bytes);
        let request_id = cursor.byte()?;
        let header_len = cursor.pair()?;
        let header = cursor.take(usize::from(header_len.get()))?.to_vec();
        let total = cursor.pair()?;
        let position = cursor.pair()?;
        let data_len = cursor.pair()?;
        let data = cursor.take(usize::from(data_len.get()))?.to_vec();
        if !cursor.0.is_empty() {
            return Err(ChunkError::Length);
        }
        Self::new(
            RequestId::new(request_id).ok_or(ChunkError::NotSevenBit { offset: 0 })?,
            ChunkNumber::total_from_wire(total),
            position.into(),
            header,
            data,
        )
    }
}

impl Chunk {
    /// A chunk.
    ///
    /// # Errors
    ///
    /// [`ChunkError::HeaderDataNotInFirstChunk`] for a `header` that is not empty
    /// unless `position` is chunk 1, [`ChunkError::HeaderTooLong`] and
    /// [`ChunkError::DataTooLong`] for a field past its 14-bit length, and
    /// [`ChunkError::NotSevenBit`] for a byte with its top bit set.
    pub fn new(
        request_id: RequestId,
        total: Option<ChunkNumber>,
        position: NumberOfThisChunk,
        header: Vec<u8>,
        data: Vec<u8>,
    ) -> Result<Self, ChunkError> {
        if !header.is_empty() && position != NumberOfThisChunk::Number(ChunkNumber::FIRST) {
            return Err(ChunkError::HeaderDataNotInFirstChunk);
        }
        let header_len = U14::from_len(header.len())
            .filter(|len| usize::from(len.get()) <= MAX_HEADER_DATA_LEN)
            .ok_or(ChunkError::HeaderTooLong { len: header.len() })?;
        let data_len = U14::from_len(data.len())
            .filter(|len| usize::from(len.get()) <= MAX_PROPERTY_DATA_LEN)
            .ok_or(ChunkError::DataTooLong { len: data.len() })?;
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
    pub const fn request_id(&self) -> RequestId {
        self.request_id
    }

    /// The Number of Chunks in Message.
    #[must_use]
    pub const fn number_of_chunks(&self) -> Option<ChunkNumber> {
        self.total
    }

    /// The Number of This Chunk.
    #[must_use]
    pub const fn number_of_this_chunk(&self) -> NumberOfThisChunk {
        self.position
    }

    /// The Header Data: empty unless this is chunk 1.
    #[must_use]
    pub fn header_data(&self) -> &[u8] {
        &self.header
    }

    /// The Property Data of this chunk.
    #[must_use]
    pub fn property_data(&self) -> &[u8] {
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
        out.extend(self.header_len.to_le_bytes());
        out.extend(&self.header);
        out.extend(ChunkNumber::total_to_wire(self.total).to_le_bytes());
        out.extend(U14::from(self.position).to_le_bytes());
        out.extend(self.data_len.to_le_bytes());
        out.extend(&self.data);
        out
    }
}

/// The unread bytes of a chunk.
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ChunkError> {
        if self.0.len() < n {
            return Err(ChunkError::Length);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8, ChunkError> {
        Ok(self.take(1)?[0])
    }

    /// A 14-bit value of two bytes, least significant first.
    fn pair(&mut self) -> Result<U14, ChunkError> {
        let two = self.take(2)?;
        // A low byte that is 7-bit leaves the high one, at offset 1.
        U14::from_le_bytes([two[0], two[1]]).ok_or_else(|| ChunkError::NotSevenBit {
            offset: usize::from(two[0] < 0x80),
        })
    }
}

#[cfg(test)]
mod tests;
