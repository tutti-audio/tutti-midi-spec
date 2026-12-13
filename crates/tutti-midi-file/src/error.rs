//! What a read of a MIDI file of unknown kind refused: [`ReadError`], and
//! [`TooLargeError`], shared by both kinds.

use thiserror::Error;

use crate::{ClipReadError, SmfReadError};

/// Why a MIDI file of a kind the caller did not know could not be read
/// ([`MidiFile::from_bytes`](crate::MidiFile::from_bytes)).
///
/// A file that is cut off is an error and never a shorter file: what was read
/// before the end is not returned.
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum ReadError {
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

/// A count or length the writer cannot hold: past the format's fields (SMF 1.0
/// section 1.1: an event past 2^28 bytes, a chunk past 4 GB) or past what the
/// writer allocates (a gap whose NOOP restarts alone would be over 4 GB, which
/// M2-116 section 3.2.2 itself does not bound).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[error("larger than the writer holds")]
pub struct TooLargeError;
