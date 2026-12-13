//! Splitting one Property Exchange message into the chunks that carry it (M2-101
//! §8.3, M2-103 §5.2).

use tutti_midi_ci::{
    ChunkNo, ChunkPosition, ChunkTotal, MESSAGE_OVERHEAD, MaxSysexSize, PE_MAX_CHUNK_DATA_LEN,
    PeChunk, PeChunkError, PeRequestId,
};

use crate::header::{PeHeader, PeHeaderSizeError};

/// A message that cannot be split into chunks.
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SplitError {
    /// The header does not fit the Receivable Maximum SysEx Message Size.
    #[error(transparent)]
    Header(#[from] PeHeaderSizeError),
    /// A chunk cannot be made of the pieces.
    #[error(transparent)]
    Chunk(#[from] PeChunkError),
    /// The message needs more chunks than the 14-bit count holds.
    #[error(
        "the message needs {needed} chunks and a count holds at most {}",
        ChunkNo::MAX
    )]
    TooManyChunks {
        /// The chunks it needs.
        needed: usize,
    },
}

/// Splits one Property Exchange message into the chunks that carry it.
///
/// `header` goes in chunk 1 only (M2-101 §8.3.1) and `body` is the Property
/// Data, already in its [`PeEncoding`](crate::encoding::PeEncoding). Every chunk is a SysEx
/// message of at most `max` bytes, and holds at most [`PE_MAX_CHUNK_DATA_LEN`]
/// bytes of data. A message with no Property Data is one chunk, numbered 1 of 1
/// (§8.3.2); any other counts its chunks in each, so the Number of Chunks in
/// Message is never the unknown 0 and the last chunk's number equals it.
///
/// # Errors
///
/// [`SplitError::Header`] when the header alone does not fit `max`,
/// [`SplitError::Chunk`] for a body byte with its top bit set and
/// [`SplitError::TooManyChunks`] for a body past 16383 chunks.
pub fn split_message(
    request_id: PeRequestId,
    header: &PeHeader,
    body: &[u8],
    max: MaxSysexSize,
) -> Result<Vec<PeChunk>, SplitError> {
    if let Some(at) = tutti_ump::sysex7::first_non_seven_bit(body) {
        return Err(PeChunkError::NotSevenBit { at }.into());
    }
    let header = header.encode(max)?;
    let room = (max.get() as usize).saturating_sub(MESSAGE_OVERHEAD);
    let first_room = (room - header.len()).min(PE_MAX_CHUNK_DATA_LEN);
    let next_room = room.min(PE_MAX_CHUNK_DATA_LEN);
    let first_len = first_room.min(body.len());
    let (first, rest) = body.split_at(first_len);
    let needed = 1 + rest.len().div_ceil(next_room);
    let count = u16::try_from(needed)
        .ok()
        .and_then(ChunkNo::new)
        .ok_or(SplitError::TooManyChunks { needed })?;
    let total = ChunkTotal::Known(count);
    let mut chunks = Vec::with_capacity(needed);
    chunks.push(PeChunk::new(
        request_id,
        total,
        ChunkPosition::Number(ChunkNo::FIRST),
        header,
        first.to_vec(),
    )?);
    let mut number = ChunkNo::FIRST;
    for data in rest.chunks(next_room) {
        number = number.next().ok_or(SplitError::TooManyChunks { needed })?;
        chunks.push(PeChunk::new(
            request_id,
            total,
            ChunkPosition::Number(number),
            Vec::new(),
            data.to_vec(),
        )?);
    }
    Ok(chunks)
}

#[cfg(test)]
mod tests;
