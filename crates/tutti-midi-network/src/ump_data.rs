//! [`UmpData`]: the UMP Data Command (M2-124 section 7.1).

use tutti_ump::{Ump, split_stream};

use crate::SequenceNumber;

/// The most 32-bit words a UMP Data Command carries (M2-124 Table 29).
pub const MAX_UMP_DATA_WORDS: usize = 64;

/// A UMP Data Command (M2-124 section 7.1): zero or more whole UMPs under one
/// sequence number. No UMP is split across commands, so the words always
/// divide into packets.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UmpData {
    pub(crate) sequence: SequenceNumber,
    pub(crate) words: Vec<u32>,
}

/// Why a UMP Data Command cannot be built or read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum UmpDataError {
    /// The packets take more than 64 words.
    #[error("the packets take {words} words, and a UMP Data Command carries at most 64")]
    TooLong {
        /// The words the packets take.
        words: usize,
    },
    /// The words end inside a packet.
    #[error("the words end inside a UMP")]
    EndsInsidePacket,
}

impl UmpData {
    /// A command carrying `packets` under `sequence`; empty `packets` make the
    /// zero-length command that declares an idle period.
    ///
    /// # Errors
    ///
    /// [`UmpDataError::TooLong`] when the packets take more than 64 words.
    pub fn new(sequence: SequenceNumber, packets: &[Ump]) -> Result<Self, UmpDataError> {
        let words: usize = packets.iter().map(|p| p.words().len()).sum();
        if words > MAX_UMP_DATA_WORDS {
            return Err(UmpDataError::TooLong { words });
        }
        Ok(Self {
            sequence,
            words: packets
                .iter()
                .flat_map(|p| p.words().iter().copied())
                .collect(),
        })
    }

    /// The zero-length command that declares an idle period (M2-124 section
    /// 7.2.1).
    #[must_use]
    pub const fn idle(sequence: SequenceNumber) -> Self {
        Self {
            sequence,
            words: Vec::new(),
        }
    }

    /// `packets` cut into commands of at most 64 words, none splitting a UMP,
    /// numbered `first`, `first + 1` and on.
    #[must_use]
    pub fn chunks(first: SequenceNumber, packets: &[Ump]) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        let mut sequence = first;
        let mut current: Vec<u32> = Vec::new();
        for packet in packets {
            let words = packet.words();
            if current.len() + words.len() > MAX_UMP_DATA_WORDS {
                out.push(Self {
                    sequence,
                    words: std::mem::take(&mut current),
                });
                sequence = sequence.next();
            }
            current.extend_from_slice(words);
        }
        if !current.is_empty() {
            out.push(Self {
                sequence,
                words: current,
            });
        }
        out
    }

    /// A command read from its payload words.
    pub(crate) fn from_words(
        sequence: SequenceNumber,
        words: Vec<u32>,
    ) -> Result<Self, UmpDataError> {
        // A payload ends on a packet boundary, or its last packet is cut.
        let whole: usize = split_stream(&words).map(|p| p.words().len()).sum();
        if whole != words.len() {
            return Err(UmpDataError::EndsInsidePacket);
        }
        if words.len() > MAX_UMP_DATA_WORDS {
            return Err(UmpDataError::TooLong { words: words.len() });
        }
        Ok(Self { sequence, words })
    }

    /// The sequence number.
    #[must_use]
    pub const fn sequence(&self) -> SequenceNumber {
        self.sequence
    }

    /// The payload words.
    #[must_use]
    pub fn words(&self) -> &[u32] {
        &self.words
    }

    /// The packets, in the order sent.
    pub fn packets(&self) -> impl Iterator<Item = Ump> + '_ {
        split_stream(&self.words)
    }
}
