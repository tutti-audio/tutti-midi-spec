//! What building or reading a Clip File refused: [`ReadError`],
//! [`BuildError`], [`Part`] and [`Unsupported`].

use thiserror::Error;

use crate::Tick;
use crate::clip::ParseError;
use crate::limit::TooLarge;

/// Why a Clip File could not be read
/// ([`Clip::from_bytes`](crate::Clip::from_bytes)).
///
/// The rules it names are M2-116 sections 3 to 7.
#[derive(Error, Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadError {
    /// The bytes are not a valid Clip File or end too soon. `error` says which
    /// rule was broken; `word` says where.
    #[error("clip file at word {word}: {error}")]
    Parse {
        /// The position, counted in 32-bit words after the `SMF2CLIP`
        /// signature, of the message that broke the rule; if the file ended
        /// before a required message appeared, the position where it ended.
        word: usize,
        /// The rule broken.
        error: ParseError,
    },

    /// The messages were read but cannot form a valid Clip File, for the
    /// reasons in [`BuildError`].
    #[error(transparent)]
    Build(#[from] BuildError),
}

/// Whether an error concerns the configuration header or the sequence.
///
/// The parts are M2-116 section 6 (Clip Configuration Header) and section 7 (Clip Sequence Data).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The configuration header (M2-116 section 6), which has its own
    /// timeline.
    ConfigurationHeader,
    /// The Sequence Data (section 7).
    SequenceData,
}

/// Why a header and sequence cannot be made into a Clip File. Returned by
/// [`Clip::new`](crate::Clip::new) and by a read.
///
/// Each variant is one rule of M2-116, with where it was broken.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BuildError {
    /// The messages break a structural rule of M2-116 that a read also
    /// enforces. The [`ParseError`] names it: a second Set Tempo or Time
    /// Signature in the header, a header Set Tempo or Time Signature out of
    /// place, a Set Profile On that cannot be read, or a Property Exchange
    /// message (sections 6 to 6.2, 6.4 and 7.2). A build raises no other
    /// [`ParseError`] variant: the rest are rules of the byte stream.
    #[error("the clip is not well formed")]
    Parse(#[from] ParseError),
    /// A Flex Data message (a text of several packets) is interrupted by
    /// another message, or has no End: a message between its Start and End is
    /// only a Continue of it or a System Real Time message (M2-104 section
    /// 7.5.2).
    #[error("{part:?}: a Flex Data message is interrupted or left open at tick {}", tick.get())]
    TextInterrupted {
        /// The part it is in.
        part: Part,
        /// The tick of the message that interrupts it, or of the last message
        /// of the part if it is never ended.
        tick: Tick,
    },
    /// The Clip File cannot hold a message.
    #[error("{part:?}: {message}")]
    Unsupported {
        /// The part it is in.
        part: Part,
        /// Which message it cannot hold.
        message: Unsupported,
    },
    /// A gap between two messages is so long it would need more padding (NOOP)
    /// messages than this crate will write (over 4 GiB of them). M2-116
    /// section 3.2.2 sets no such limit; this one protects against huge
    /// allocations.
    #[error("a value is too large to write")]
    TooLarge,
    /// The Set Tempo messages cannot form a tempo map: two changes fall on ticks
    /// so large (past 2^53) that they become the same position. A clip the
    /// writer accepts cannot reach this.
    #[error("the clip's tempo messages do not make a tempo map")]
    Tempo(#[from] tutti_tempo::TempoError),
}

/// Why a Clip File cannot hold a particular message ([`BuildError::Unsupported`]):
/// it is one of the file's own structure messages (a Utility message, Start of
/// Clip or End of Clip).
///
/// The structure messages are M2-116 sections 3.2 and 7.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Unsupported {
    /// A Utility message is the Clip File's own structure.
    #[error("a Utility message is the Clip File's own structure")]
    Utility,
    /// Start and End of Clip are the Clip File's own structure.
    #[error("Start of Clip and End of Clip are the Clip File's own structure")]
    StartOrEndOfClip,
}

impl From<TooLarge> for BuildError {
    fn from(_: TooLarge) -> Self {
        Self::TooLarge
    }
}

#[cfg(test)]
mod tests;
