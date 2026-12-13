//! What a read of a MIDI file of unknown kind refused: [`ReadError`].

use thiserror::Error;

/// The error returned by [`MidiFile::from_bytes`](crate::MidiFile::from_bytes):
/// the data is not a MIDI file ([`Unrecognized`](Self::Unrecognized)), or it
/// is one but is malformed ([`Smf`](Self::Smf), [`Clip`](Self::Clip)).
///
/// The two file types are SMF 1.0 section 2 and the M2-116 File Header (section 5).
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum ReadError {
    /// The data begins with the signature of neither kind of file, so no
    /// attempt was made to read it.
    #[error("not a Standard MIDI File or a MIDI 2.0 Clip File")]
    Unrecognized,

    /// The data is a Standard MIDI File that cannot be read.
    #[error(transparent)]
    Smf(#[from] crate::smf::read::ReadError),

    /// The data is a Clip File that cannot be read.
    #[error(transparent)]
    Clip(#[from] crate::clip::ReadError),
}
