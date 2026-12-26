//! Chunks: the pieces a long Property Exchange message is sent in (M2-101 §8.3, M2-103 §5.2).
//!
//! A list of 500 sounds does not fit one message. It is cut into numbered chunks that carry the
//! same Request ID, so the receiver can join them.

use alloc::vec::Vec;
use tutti_midi1::data_format::first_non_seven_bit;
use tutti_midi1::{U7, U14};
use tutti_units::Unit;

/// The most bytes of header text in a chunk, 16383 (M2-101 §8.7, Table 33).
pub const MAX_HEADER_DATA_LEN: usize = 0x3FFF;

/// The bytes of a Property Exchange message that are neither header text nor data, from `F0` to
/// `F7` (M2-101 Tables 33 and 34).
///
/// A message with no data is not cut into chunks (M2-101 §8.3.2). Its header text fits if it is at
/// most the other device's maximum size less this.
pub const MESSAGE_OVERHEAD: usize = 1 + 13 + 1 + 2 + 6 + 1;

/// The most data bytes in a chunk, 16383 (M2-101 Tables 33 to 35).
pub const MAX_PROPERTY_DATA_LEN: usize = 0x3FFF;

/// A number, 0 to 127, that ties a question, its chunks and its answer together (M2-103 §5.3).
///
/// It is unique among the exchanges in progress between two devices.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::property_exchange::RequestId;
///
/// assert_eq!(RequestId::new(127).unwrap().get(), 127);
/// assert!(RequestId::new(128).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a request id (0 to 127)", valid = |raw| raw < RequestId::COUNT))]
pub struct RequestId(u8);

impl RequestId {
    /// How many Request IDs there are.
    pub const COUNT: u8 = 128;
}

/// The number of a chunk, counting from 1, or how many chunks there are: 1 to 16383 (M2-101 §8.3,
/// Table 33).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::property_exchange::ChunkNumber;
/// use tutti_midi1::U14;
///
/// assert_eq!(ChunkNumber::FIRST.next().unwrap().get(), 2);
/// // On the wire, a total of 0 means "I do not know yet".
/// assert_eq!(ChunkNumber::total_from_wire(U14::MIN), None);
/// assert_eq!(ChunkNumber::total_to_wire(None), U14::MIN);
/// ```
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

/// A chunk number of 0: chunks count from 1 (M2-101 §8.3).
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
    /// The largest, 16383.
    pub const MAX: u16 = U14::MAX.get();

    /// The first chunk.
    pub const FIRST: Self = Self::new(1).unwrap();

    /// Returns the total a wire value names, or `None` for 0: the sender does not know it yet, and
    /// the last chunk will say.
    ///
    /// See the [`ChunkNumber`] example.
    #[must_use]
    pub fn total_from_wire(wire: U14) -> Option<Self> {
        Self::try_from(wire).ok()
    }

    /// Returns the wire value of a total: 0 for `None`.
    ///
    /// See the [`ChunkNumber`] example.
    #[must_use]
    pub fn total_to_wire(total: Option<Self>) -> U14 {
        total.map_or(U14::MIN, U14::from)
    }

    /// Returns the number after this one, or `None` past 16383.
    ///
    /// See the [`ChunkNumber`] example.
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        Self::new(self.get() + 1)
    }
}

/// Where a chunk sits in its message (M2-101 §8.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumberOfThisChunk {
    /// Its place, from 1.
    Number(ChunkNumber),
    /// Sent as 0 on a last chunk: the sender cannot say whether the data is complete, so throw the
    /// message away.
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

/// Why a chunk cannot be built (M2-101 §8.3, §8.3.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ChunkError {
    /// Only the first chunk carries header text (§8.3.1).
    #[error("only the first chunk carries Header Data")]
    HeaderDataNotInFirstChunk,
    /// More header text than the length field counts.
    #[error("the header is {len} bytes and a chunk holds at most {MAX_HEADER_DATA_LEN}")]
    HeaderTooLong {
        /// Its length.
        len: usize,
    },
    /// More data than the length field counts.
    #[error("the data is {len} bytes and a chunk holds at most {MAX_PROPERTY_DATA_LEN}")]
    DataTooLong {
        /// Its length.
        len: usize,
    },
    /// A byte of 128 or more.
    #[error("byte {offset} has its top bit set")]
    NotSevenBit {
        /// Where the byte is in its field.
        offset: usize,
    },
    /// The bytes end early, or go on after the last field.
    #[error("the chunk's fields do not fill its bytes")]
    Length,
}

/// One piece of a Property Exchange message: the fields from the Request ID to the data (M2-101
/// Tables 33 to 35).
///
/// The fields are private, so a chunk always obeys the rules: header text only in the first chunk
/// (§8.3.1), and each field at most 16383 bytes.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::property_exchange::{
///     Chunk, ChunkError, ChunkNumber, NumberOfThisChunk, RequestId,
/// };
///
/// let id = RequestId::new(5).unwrap();
/// let two = ChunkNumber::new(2).unwrap();
/// let at = NumberOfThisChunk::Number(two);
/// let chunk = Chunk::new(id, Some(two), at, Vec::new(), b"more".to_vec()).unwrap();
/// assert_eq!(chunk.property_data(), b"more");
/// // Header text belongs in chunk 1.
/// let wrong = Chunk::new(id, Some(two), at, b"{}".to_vec(), Vec::new());
/// assert_eq!(wrong, Err(ChunkError::HeaderDataNotInFirstChunk));
/// // The bytes read back.
/// let bytes = chunk.encode_fields();
/// assert_eq!(Chunk::try_from(&bytes[..]), Ok(chunk));
/// ```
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

    /// Reads the bytes [`encode_fields`](Self::encode_fields) writes.
    ///
    /// # Errors
    ///
    /// Returns [`ChunkError::Length`] if the lengths do not fill `bytes`, and the errors of
    /// [`new`](Self::new).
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
    /// Creates a chunk.
    ///
    /// # Errors
    ///
    /// Returns [`ChunkError::HeaderDataNotInFirstChunk`] for header text outside chunk 1,
    /// [`ChunkError::HeaderTooLong`] or [`ChunkError::DataTooLong`] for a field that is too long,
    /// and [`ChunkError::NotSevenBit`] for a byte of 128 or more. See the [type page](Chunk).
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

    /// Returns the Request ID.
    #[must_use]
    pub const fn request_id(&self) -> RequestId {
        self.request_id
    }

    /// Returns the total number of chunks, `None` if not known.
    #[must_use]
    pub const fn number_of_chunks(&self) -> Option<ChunkNumber> {
        self.total
    }

    /// Returns which chunk this is.
    #[must_use]
    pub const fn number_of_this_chunk(&self) -> NumberOfThisChunk {
        self.position
    }

    /// Returns the header text: empty unless this is chunk 1.
    #[must_use]
    pub fn header_data(&self) -> &[u8] {
        &self.header
    }

    /// Returns this chunk's data.
    #[must_use]
    pub fn property_data(&self) -> &[u8] {
        &self.data
    }

    /// Returns the length of the whole message, `F0` and `F7` included, which must fit the
    /// receiver.
    #[must_use]
    pub fn sysex_len(&self) -> usize {
        MESSAGE_OVERHEAD + self.header.len() + self.data.len()
    }

    /// Returns the fields from the Request ID to the data, as they follow the destination MUID.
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
