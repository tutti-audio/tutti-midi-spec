//! The [`ReadError`] of a file of unknown kind.

use thiserror::Error;

/// Why [`MidiFile::from_bytes`](crate::MidiFile::from_bytes) failed.
///
/// Either the bytes are no MIDI file, or they are one that is malformed. The two file types are SMF
/// 1.0 section 2 and the M2-116 File Header (section 5).
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum ReadError {
    /// The bytes start like neither kind of file, so nothing was read.
    #[error("not a Standard MIDI File or a MIDI 2.0 Clip File")]
    Unrecognized,

    /// A Standard MIDI File that cannot be read.
    #[error(transparent)]
    Smf(#[from] crate::smf::read::ReadError),

    /// A Clip File that cannot be read.
    #[error(transparent)]
    Clip(#[from] crate::clip::ReadError),
}
