//! What a read of a MIDI file of unknown kind refused: [`ReadError`], and
//! [`TooLargeError`], shared by both kinds.

use thiserror::Error;

/// The error returned by [`MidiFile::from_bytes`](crate::MidiFile::from_bytes):
/// the data is not a MIDI file ([`UnknownFormat`](Self::UnknownFormat)), or it
/// is one but is malformed ([`Smf`](Self::Smf), [`Clip`](Self::Clip)).
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum ReadError {
    /// The data begins with the signature of neither kind of file, so no
    /// attempt was made to read it.
    #[error("not a Standard MIDI File or a MIDI 2.0 Clip File")]
    UnknownFormat,

    /// The data is a Standard MIDI File that cannot be read.
    #[error(transparent)]
    Smf(#[from] crate::smf::ReadError),

    /// The data is a Clip File that cannot be read.
    #[error(transparent)]
    Clip(#[from] crate::clip::ReadError),
}

/// A value is too large to write.
///
/// A Standard MIDI File limits an event to 2^28 bytes and a chunk to 4 GiB
/// (SMF 1.0 section 1.1), and this crate also refuses a Clip File gap that
/// would need more than 4 GiB of padding messages (M2-116 section 3.2.2 sets
/// no such limit).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[error("a value is too large to write")]
pub struct TooLargeError;
