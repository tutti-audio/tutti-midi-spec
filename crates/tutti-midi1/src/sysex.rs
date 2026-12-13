//! System Exclusive ids (MIDI 1.0 Detailed Specification, Manufacturer SysEx ID Numbers): the
//! one- and three-byte [`ManufacturerId`] and the Universal ids.

mod manufacturer;

pub use manufacturer::{ManufacturerBytesError, ManufacturerId};

use crate::U7;

/// A run of a System Exclusive message's data bytes, at most [`Chunk::CAPACITY`] of them: what a
/// byte-stream reader yields while a message is open, so its state stays bounded. A message of
/// up to six bytes is one chunk that begins and ends; a longer one is a run of chunks, the first
/// beginning it and the last ending it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chunk {
    bytes: [U7; Self::CAPACITY],
    len: u8,
    begins: bool,
    ends: bool,
}

impl Chunk {
    /// The most data bytes of one chunk.
    pub const CAPACITY: usize = 6;

    /// The chunk of `bytes` (the first [`CAPACITY`](Self::CAPACITY) of them, when there are more);
    /// `begins` when no chunk of its message came before it and `ends` when none comes after.
    #[must_use]
    pub fn new(bytes: &[U7], begins: bool, ends: bool) -> Self {
        let kept = &bytes[..bytes.len().min(Self::CAPACITY)];
        let mut data = [U7::MIN; Self::CAPACITY];
        data[..kept.len()].copy_from_slice(kept);
        Self {
            bytes: data,
            len: u8::try_from(kept.len()).unwrap_or(0),
            begins,
            ends,
        }
    }

    /// The data bytes, between `0xF0` and `0xF7` of the whole message.
    #[must_use]
    pub fn bytes(&self) -> &[U7] {
        self.bytes.split_at(usize::from(self.len)).0
    }

    /// Whether this is the first chunk of its message: the `0xF0` came just before it.
    #[must_use]
    pub const fn begins(&self) -> bool {
        self.begins
    }

    /// Whether this is the last chunk of its message: the `0xF7` came just after it.
    #[must_use]
    pub const fn ends(&self) -> bool {
        self.ends
    }
}
