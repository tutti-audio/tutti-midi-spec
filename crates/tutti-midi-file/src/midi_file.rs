//! What a read of a MIDI file of unknown kind needs: the [`Kind`] its first
//! bytes name and the [`ReadError`] a read gives. [`MidiFile`](crate::MidiFile)
//! is the file itself.

mod error;
pub(crate) mod file;
mod kind;

pub use error::ReadError;
pub use kind::Kind;
