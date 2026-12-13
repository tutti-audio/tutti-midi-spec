//! [`UmpData`]: the UMP Data Command (M2-124 section 7.1).

use tutti_ump::{Ump, packets};

use crate::SequenceNumber;

/// The most 32-bit words a UMP Data Command carries (M2-124 Table 29).
pub(crate) const MAX_UMP_DATA_WORDS: usize = 64;

/// A UMP Data Command (M2-124 section 7.1): zero or more whole UMPs under one
/// sequence number. No UMP is split across commands, so the words always
/// divide into packets.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct UmpData {
    sequence: SequenceNumber,
    packets: Vec<Ump>,
}

/// Why a UMP Data Command cannot be built or read.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub(crate) enum UmpDataError {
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

/// The words `packets` take.
fn word_count(packets: &[Ump]) -> usize {
    packets.iter().map(|p| p.words().len()).sum()
}

impl UmpData {
    /// A command carrying `packets` under `sequence`; empty `packets` make the
    /// zero-length command that declares an idle period.
    ///
    /// # Errors
    ///
    /// [`UmpDataError::TooLong`] when the packets take more than 64 words.
    #[cfg(test)]
    pub(crate) fn new(
        sequence: SequenceNumber,
        packets: impl IntoIterator<Item = Ump>,
    ) -> Result<Self, UmpDataError> {
        let packets: Vec<Ump> = packets.into_iter().collect();
        let words = word_count(&packets);
        if words > MAX_UMP_DATA_WORDS {
            return Err(UmpDataError::TooLong { words });
        }
        Ok(Self { sequence, packets })
    }

    /// The zero-length command that declares an idle period (M2-124 section
    /// 7.2.1).
    #[must_use]
    pub(crate) const fn idle(sequence: SequenceNumber) -> Self {
        Self {
            sequence,
            packets: Vec::new(),
        }
    }

    /// `packets` cut into commands of at most 64 words, none splitting a UMP,
    /// numbered `first`, `first + 1` and on.
    #[must_use]
    pub(crate) fn chunks(
        first: SequenceNumber,
        packets: impl IntoIterator<Item = Ump>,
    ) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        let mut sequence = first;
        let mut current: Vec<Ump> = Vec::new();
        let mut used = 0;
        for packet in packets {
            let words = packet.words().len();
            if used + words > MAX_UMP_DATA_WORDS {
                out.push(Self {
                    sequence,
                    packets: std::mem::take(&mut current),
                });
                sequence = sequence.next();
                used = 0;
            }
            current.push(packet);
            used += words;
        }
        if !current.is_empty() {
            out.push(Self {
                sequence,
                packets: current,
            });
        }
        out
    }

    /// A command read from its payload words.
    pub(crate) fn from_words(
        sequence: SequenceNumber,
        words: &[u32],
    ) -> Result<Self, UmpDataError> {
        let mut split = packets(words);
        let packets: Vec<Ump> = split.by_ref().collect();
        if !split.remainder().is_empty() {
            return Err(UmpDataError::EndsInsidePacket);
        }
        if words.len() > MAX_UMP_DATA_WORDS {
            return Err(UmpDataError::TooLong { words: words.len() });
        }
        Ok(Self { sequence, packets })
    }

    /// The sequence number.
    #[must_use]
    pub(crate) const fn sequence(&self) -> SequenceNumber {
        self.sequence
    }

    /// The packets, in the order sent.
    #[must_use]
    pub(crate) fn packets(&self) -> &[Ump] {
        &self.packets
    }

    /// The payload words: every packet's words in order.
    pub(crate) fn words(&self) -> impl Iterator<Item = u32> + '_ {
        self.packets.iter().flat_map(|p| p.words().iter().copied())
    }

    /// How many words the payload takes.
    #[must_use]
    pub(crate) fn word_count(&self) -> usize {
        word_count(&self.packets)
    }
}
