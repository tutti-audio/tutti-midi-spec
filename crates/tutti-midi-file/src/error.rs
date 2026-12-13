//! What a read or a write of a file refused: [`ReadError`] and its kinds' errors,
//! the errors of building a Clip File, and [`WriteError`].

use thiserror::Error;

use crate::{ClipFileError, SmfParseError, Tick, TracksError};

/// Why a MIDI file of a kind the caller did not know could not be read
/// ([`MidiFile::read`](crate::MidiFile::read)).
///
/// A file that is cut off is an error and never a shorter file: what was read
/// before the end is not returned.
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum ReadError {
    /// The source could not be opened or read.
    #[error("could not read the file")]
    Io(#[source] std::io::Error),

    /// The leading bytes match neither kind's magic, so no decoder ran.
    /// Distinct from a parse failure: "this is not a MIDI file" is a different
    /// thing to fix than "this MIDI file is malformed".
    #[error("not a Standard MIDI File or a MIDI 2.0 Clip File")]
    UnknownFormat,

    /// The bytes are a Standard MIDI File that does not read.
    #[error(transparent)]
    Smf(#[from] SmfReadError),

    /// The bytes are a Clip File that does not read.
    #[error(transparent)]
    Clip(#[from] ClipReadError),
}

/// Why a Standard MIDI File could not be read
/// ([`StandardMidiFile::from_bytes`](crate::StandardMidiFile::from_bytes)).
#[derive(Error, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SmfReadError {
    /// The bytes are not a well-formed SMF, or are cut off.
    #[error("SMF{} at byte {offset}: {cause}", std::fmt::from_fn(|f| track.map_or(Ok(()), |t| write!(f, " track {t}"))))]
    Parse {
        /// The track chunk (counted from 0, alien chunks not counted) the
        /// event is in; `None` for the header and the chunk framing.
        track: Option<usize>,
        /// The byte offset in the file where the header, chunk or event that
        /// was refused starts; for a file with fewer tracks than its header
        /// declares, the length of the file.
        offset: usize,
        /// What was wrong.
        cause: SmfParseError,
    },

    /// The decoded tracks are refused as the constructor refuses them: tempo
    /// events that do not make a tempo map, or a file past the format's
    /// length fields.
    #[error(transparent)]
    Tracks(#[from] TracksError),
}

/// Why a Clip File could not be read
/// ([`ClipFile::from_bytes`](crate::ClipFile::from_bytes)).
#[derive(Error, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClipReadError {
    /// The bytes are not a well-formed Clip File, or are cut off.
    #[error("clip file at word {word}: {cause}")]
    Parse {
        /// The index of the 32-bit word (after the magic) where the rule that
        /// refused began to match: the Delta Clockstamps before a message
        /// belong to it. A rule that ran out of packets without a start is
        /// at the word the input had reached.
        word: usize,
        /// The rule broken.
        cause: ClipFileError,
    },

    /// The decoded messages are refused as the constructor refuses them: tempo
    /// messages that do not make a tempo map, or a clip past the writer's
    /// bound.
    #[error(transparent)]
    Build(#[from] ClipBuildError),
}

/// A count or length the writer cannot hold: past the format's fields (SMF 1.0
/// section 1.1: an event past 2^28 bytes, a chunk past 4 GB) or past what the
/// writer allocates (a gap whose NOOP restarts alone would be over 4 GB, which
/// M2-116 section 3.2.2 itself does not bound).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[error("larger than the writer holds")]
pub struct TooLargeError;

/// Which part of a Clip File an error is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ClipPart {
    /// The configuration header (M2-116 section 6), on a clock of its own.
    Header,
    /// The Sequence Data (section 7).
    Sequence,
}

/// Why the header and sequence cannot make a Clip File
/// ([`ClipFile::new`](crate::ClipFile::new), and a read): each variant is one
/// rule of M2-116, with where it was broken.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ClipBuildError {
    /// The messages break a rule of the format that a read enforces as well. The
    /// [`ClipFileError`] is one of the header's rules (M2-116 sections 6 to
    /// 6.2): [`DuplicateHeaderTempo`](ClipFileError::DuplicateHeaderTempo),
    /// [`MisplacedHeaderTempo`](ClipFileError::MisplacedHeaderTempo),
    /// [`DuplicateHeaderTimeSignature`](ClipFileError::DuplicateHeaderTimeSignature),
    /// [`MisplacedHeaderTimeSignature`](ClipFileError::MisplacedHeaderTimeSignature)
    /// or [`ProfileOn`](ClipFileError::ProfileOn); or
    /// [`PropertyExchange`](ClipFileError::PropertyExchange), a MIDI-CI Property
    /// Exchange message in the header or the sequence (sections 6.4 and 7.2). A
    /// build raises no other variant: the rest are rules of the byte stream.
    #[error("the clip is not well formed")]
    Format(#[from] ClipFileError),
    /// A Flex Data message (a text of several packets) is interrupted by
    /// another message, or has no End: a message between its Start and End is
    /// only a Continue of it or a System Real Time message (M2-104 section
    /// 7.5.2).
    #[error("{part:?}: a Flex Data message is interrupted or left open at tick {}", at.get())]
    TextInterrupted {
        /// The part it is in.
        part: ClipPart,
        /// The tick of the message that interrupts it, or of the last message
        /// of the part if it is never ended.
        at: Tick,
    },
    /// The Clip File cannot hold a message.
    #[error("{part:?}: {refusal}")]
    Refused {
        /// The part it is in.
        part: ClipPart,
        /// Which rule it broke.
        refusal: ClipRefusalError,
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

/// Why a Clip File cannot hold a message ([`ClipBuildError::Refused`]).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ClipRefusalError {
    /// A Utility message is the Clip File's own structure.
    #[error("a Utility message is the Clip File's own structure")]
    Utility,
    /// Start and End of Clip are the Clip File's own structure.
    #[error("Start of Clip and End of Clip are the Clip File's own structure")]
    Structure,
}

/// Why a file could not be written ([`StandardMidiFile::write`](crate::StandardMidiFile::write) and [`ClipFile::write`](crate::ClipFile::write)).
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum WriteError {
    /// The writer given to the write failed.
    #[error("could not write to the writer")]
    Writer(#[source] std::io::Error),
}

#[cfg(test)]
mod tests;
