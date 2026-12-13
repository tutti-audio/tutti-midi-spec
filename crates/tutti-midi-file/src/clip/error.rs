//! What building or reading a Clip File refused: [`ReadError`],
//! [`BuildError`], [`Part`] and [`RefusalError`].

use thiserror::Error;

use crate::clip::ParseError;
use crate::{Tick, TooLargeError};

/// Why a Clip File could not be read
/// ([`Clip::from_bytes`](crate::clip::Clip::from_bytes)).
#[derive(Error, Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadError {
    /// The bytes are not a well-formed Clip File, or are cut off.
    #[error("clip file at word {word}: {error}")]
    Parse {
        /// The index of the 32-bit word (after the magic) where the rule that
        /// refused began to match: the Delta Clockstamps before a message
        /// belong to it. A rule that ran out of packets without a start is
        /// at the word the input had reached.
        word: usize,
        /// The rule broken.
        error: ParseError,
    },

    /// The decoded messages are refused as the constructor refuses them: tempo
    /// messages that do not make a tempo map, or a clip past the writer's
    /// bound.
    #[error(transparent)]
    Build(#[from] BuildError),
}

/// Which part of a Clip File an error is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Part {
    /// The configuration header (M2-116 section 6), on a clock of its own.
    Header,
    /// The Sequence Data (section 7).
    Sequence,
}

/// Why the header and sequence cannot make a Clip File
/// ([`Clip::new`](crate::clip::Clip::new), and a read): each variant is one
/// rule of M2-116, with where it was broken.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BuildError {
    /// The messages break a rule of the format that a read enforces as well. The
    /// [`ParseError`] is one of the header's rules (M2-116 sections 6 to
    /// 6.2): [`DuplicateHeaderTempo`](ParseError::DuplicateHeaderTempo),
    /// [`MisplacedHeaderTempo`](ParseError::MisplacedHeaderTempo),
    /// [`DuplicateHeaderTimeSignature`](ParseError::DuplicateHeaderTimeSignature),
    /// [`MisplacedHeaderTimeSignature`](ParseError::MisplacedHeaderTimeSignature)
    /// or [`ProfileOn`](ParseError::ProfileOn); or
    /// [`PropertyExchange`](ParseError::PropertyExchange), a MIDI-CI Property
    /// Exchange message in the header or the sequence (sections 6.4 and 7.2). A
    /// build raises no other variant: the rest are rules of the byte stream.
    #[error("the clip is not well formed")]
    Format(#[from] ParseError),
    /// A Flex Data message (a text of several packets) is interrupted by
    /// another message, or has no End: a message between its Start and End is
    /// only a Continue of it or a System Real Time message (M2-104 section
    /// 7.5.2).
    #[error("{part:?}: a Flex Data message is interrupted or left open at tick {}", at.get())]
    TextInterrupted {
        /// The part it is in.
        part: Part,
        /// The tick of the message that interrupts it, or of the last message
        /// of the part if it is never ended.
        at: Tick,
    },
    /// The Clip File cannot hold a message.
    #[error("{part:?}: {refusal}")]
    Refused {
        /// The part it is in.
        part: Part,
        /// Which rule it broke.
        refusal: RefusalError,
    },
    /// A gap needs more NOOP restarts than the writer holds. The writer's
    /// bound on what it allocates is not M2-116's: the format holds any gap
    /// with NOOP restarts (section 3.2.2), and the writer refuses a gap whose
    /// restarts alone would be over 4 GB.
    #[error(transparent)]
    TooLarge(#[from] TooLargeError),
    /// The Set Tempo messages do not make a tempo map: two changes on ticks past
    /// 2^53 that share one `f64` beat. The writer's size bound keeps a clip below
    /// 2^50 ticks, so a built or read clip does not raise it.
    #[error("the clip's tempo messages do not make a tempo map")]
    Tempo(#[from] tutti_tempo::TempoError),
}

/// Why a Clip File cannot hold a message ([`BuildError::Refused`]).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RefusalError {
    /// A Utility message is the Clip File's own structure.
    #[error("a Utility message is the Clip File's own structure")]
    Utility,
    /// Start and End of Clip are the Clip File's own structure.
    #[error("Start of Clip and End of Clip are the Clip File's own structure")]
    Structure,
}

#[cfg(test)]
mod tests;
