//! Splitting one Property Exchange message into the chunks that carry it (M2-101
//! §8.3, M2-103 §5.2).

use alloc::vec::Vec;
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::property_exchange::Chunk;
use tutti_midi_ci::property_exchange::ChunkError;
use tutti_midi_ci::property_exchange::ChunkNumber;
use tutti_midi_ci::property_exchange::MAX_PROPERTY_DATA_LEN;
use tutti_midi_ci::property_exchange::MESSAGE_OVERHEAD;
use tutti_midi_ci::property_exchange::NumberOfThisChunk;
use tutti_midi_ci::property_exchange::RequestId;

use crate::header;

/// A message that cannot be split into chunks (M2-103 §5.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SplitError {
    /// The header does not fit the Receivable Maximum SysEx Message Size.
    #[error(transparent)]
    Header(#[from] header::SizeError),
    /// A chunk cannot be made of the pieces.
    #[error(transparent)]
    Chunk(#[from] ChunkError),
    /// The message needs more chunks than the 14-bit count holds.
    #[error(
        "the message needs {needed} chunks and a count holds at most {}",
        ChunkNumber::MAX
    )]
    TooManyChunks {
        /// The chunks it needs.
        needed: usize,
    },
}

/// Splits one Property Exchange message into the chunks that carry it.
///
/// `header` goes in chunk 1 only (M2-101 §8.3.1) and `body` is the Property
/// Data, already in its [`Mutual`](crate::encoding::Mutual). Every chunk is a SysEx
/// message of at most `max` bytes, and holds at most [`MAX_PROPERTY_DATA_LEN`]
/// bytes of data. A message with no Property Data is one chunk, numbered 1 of 1
/// (§8.3.2); any other counts its chunks in each, so the Number of Chunks in
/// Message is never the unknown 0 and the last chunk's number equals it.
///
/// # Errors
///
/// [`SplitError::Header`] when the header alone does not fit `max`,
/// [`SplitError::Chunk`] for a body byte with its top bit set and
/// [`SplitError::TooManyChunks`] for a body past 16383 chunks.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi_ci::property_exchange::RequestId;
/// use tutti_midi_ci_pe::chunk::split_message;
/// use tutti_midi_ci_pe::header::{self, ResourceName};
///
/// let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
/// let body = vec![0x20; 400];
/// let chunks =
///     split_message(RequestId::new(1).unwrap(), &header, &body, ReceivableMaximumSysExMessageSize::new(128).unwrap()).unwrap();
/// assert!(chunks.len() > 1);
/// ```
pub fn split_message(
    request_id: RequestId,
    header: &header::Data,
    body: &[u8],
    max: ReceivableMaximumSysExMessageSize,
) -> Result<Vec<Chunk>, SplitError> {
    if let Some(at) = tutti_midi1::data_format::first_non_seven_bit(body) {
        return Err(ChunkError::NotSevenBit { offset: at }.into());
    }
    let header = header.encode(max)?;
    let room = (max.get() as usize).saturating_sub(MESSAGE_OVERHEAD);
    let first_room = (room - header.len()).min(MAX_PROPERTY_DATA_LEN);
    let next_room = room.min(MAX_PROPERTY_DATA_LEN);
    let first_len = first_room.min(body.len());
    let (first, rest) = body.split_at(first_len);
    let needed = 1 + rest.len().div_ceil(next_room);
    let count = u16::try_from(needed)
        .ok()
        .and_then(ChunkNumber::new)
        .ok_or(SplitError::TooManyChunks { needed })?;
    let total = Some(count);
    let mut chunks = Vec::with_capacity(needed);
    chunks.push(Chunk::new(
        request_id,
        total,
        NumberOfThisChunk::Number(ChunkNumber::FIRST),
        header,
        first.to_vec(),
    )?);
    let mut number = ChunkNumber::FIRST;
    for data in rest.chunks(next_room) {
        number = number.next().ok_or(SplitError::TooManyChunks { needed })?;
        chunks.push(Chunk::new(
            request_id,
            total,
            NumberOfThisChunk::Number(number),
            Vec::new(),
            data.to_vec(),
        )?);
    }
    Ok(chunks)
}

#[cfg(test)]
mod tests;
