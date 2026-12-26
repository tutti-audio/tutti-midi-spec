//! What can go wrong reading or making a Clip File: [`ReadError`], [`BuildError`], [`Part`],
//! [`Unsupported`].

use thiserror::Error;

use crate::Tick;
use crate::clip::ParseError;
use crate::limit::TooLarge;

/// Why a Clip File could not be read.
///
/// Returned by [`Clip::from_bytes`](crate::Clip::from_bytes). The rules are those of M2-116
/// sections 3 to 7.
#[derive(Error, Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadError {
    /// The bytes are not a valid Clip File, or end too soon.
    #[error("clip file at word {word}: {error}")]
    Parse {
        /// Where: the message that broke the rule, in 32-bit words after `SMF2CLIP`, or where the
        /// file ended.
        word: usize,
        /// The rule broken.
        error: ParseError,
    },

    /// The messages were read but make no valid Clip File; see [`BuildError`].
    #[error(transparent)]
    Build(#[from] BuildError),
}

/// Which of a Clip File's two parts: the setup or the music.
///
/// M2-116 sections 6 and 7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The configuration header, with its own time (section 6).
    ConfigurationHeader,
    /// The sequence data, the music (section 7).
    SequenceData,
}

/// Why a header and sequence cannot be made into a Clip File.
///
/// Returned by [`Clip::new`](crate::Clip::new) and by a read. Each variant is a rule of M2-116,
/// with where it broke.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BuildError {
    /// The messages break a structure rule that a read also checks, named by the [`ParseError`].
    ///
    /// It is one of: a second Set Tempo or Time Signature in the header, one out of place, an
    /// unreadable Set Profile On, or a Property Exchange message (M2-116 sections 6 to 6.2, 6.4,
    /// 7.2). The other variants are rules of the bytes and do not arise here.
    #[error("the clip is not well formed")]
    Parse(#[from] ParseError),
    /// A text of several packets (Flex Data) is interrupted, or has no end.
    ///
    /// Only its own Continue packets and System Real Time messages may come in between (M2-104
    /// section 7.5.2).
    #[error("{part:?}: a Flex Data message is interrupted or left open at tick {}", tick.get())]
    TextInterrupted {
        /// The part it is in.
        part: Part,
        /// The tick of the interrupting message, or of the part's last message if never ended.
        tick: Tick,
    },
    /// The file cannot hold a message.
    #[error("{part:?}: {message}")]
    Unsupported {
        /// The part it is in.
        part: Part,
        /// The message it cannot hold.
        message: Unsupported,
    },
    /// A gap between messages would need over 4 GiB of padding (NOOP) messages.
    ///
    /// This protects against huge allocations; M2-116 section 3.2.2 sets no limit.
    #[error("a value is too large to write")]
    TooLarge,
    /// The tempo messages make no tempo map: two fall on ticks so large (past 2^53) that they are
    /// one position.
    ///
    /// A clip the writer accepts cannot reach this.
    #[error("the clip's tempo messages do not make a tempo map")]
    Tempo(#[from] tutti_tempo::TempoError),
}

/// A message a Clip File cannot hold, because it is part of the file's own structure.
///
/// M2-116 sections 3.2 and 7.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Unsupported {
    /// A Utility message.
    #[error("a Utility message is the Clip File's own structure")]
    Utility,
    /// Start of Clip or End of Clip.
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
