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

/// Why a message cannot be cut into pieces (M2-103 §5.2).
///
/// # Examples
///
/// Data must be 7-bit:
///
/// ```
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi_ci::property_exchange::RequestId;
/// use tutti_midi_ci_pe::chunk::{split_message, SplitError};
/// use tutti_midi_ci_pe::header::{self, ResourceName};
///
/// let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
/// let id = RequestId::new(1).unwrap();
/// let size = ReceivableMaximumSysExMessageSize::new(128).unwrap();
/// let result = split_message(id, &header, &[0x80], size);
/// assert!(matches!(result, Err(SplitError::Chunk(_))));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SplitError {
    /// The header does not fit in one message.
    #[error(transparent)]
    Header(#[from] header::SizeError),
    /// A piece cannot be made from these bytes.
    #[error(transparent)]
    Chunk(#[from] ChunkError),
    /// The message needs more pieces than can be numbered.
    #[error(
        "the message needs {needed} chunks and a count holds at most {}",
        ChunkNumber::MAX
    )]
    TooManyChunks {
        /// How many it needs.
        needed: usize,
    },
}

/// Cuts one message into numbered pieces that each fit `max` bytes.
///
/// The header goes in piece 1 only (M2-101 §8.3.1). `body` is the data, already in its
/// [`Mutual`](crate::encoding::Mutual) encoding. Each piece also carries at most
/// [`MAX_PROPERTY_DATA_LEN`] bytes of it.
///
/// A message with no data is one piece, numbered 1 of 1 (§8.3.2). Every piece gives the true
/// total, never the "unknown" 0.
///
/// # Errors
///
/// Returns [`SplitError::Header`] if the header alone does not fit, and [`SplitError::Chunk`] for
/// a data byte with its top bit set. Returns [`SplitError::TooManyChunks`] past 16383 pieces.
///
/// # Examples
///
/// 400 bytes through messages of 128:
///
/// ```
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi_ci::property_exchange::RequestId;
/// use tutti_midi_ci_pe::chunk::split_message;
/// use tutti_midi_ci_pe::header::{self, ResourceName};
///
/// let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
/// let id = RequestId::new(1).unwrap();
/// let size = ReceivableMaximumSysExMessageSize::new(128).unwrap();
/// let chunks = split_message(id, &header, &[b' '; 400], size).unwrap();
///
/// // 104 bytes of each message are left for header and data.
/// // The 20-byte header leaves 84 in the first; the other 316 take four more.
/// assert_eq!(chunks.len(), 5);
/// assert_eq!(chunks[0].property_data().len(), 84);
///
/// // No data: one piece.
/// assert_eq!(split_message(id, &header, &[], size).unwrap().len(), 1);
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
