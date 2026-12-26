//! Reading a file when you do not know its kind.
//!
//! [`MidiFile`](crate::MidiFile) is the file; this module has its [`Kind`] and [`ReadError`].

mod error;
pub(crate) mod file;
mod kind;

pub use error::ReadError;
pub use kind::Kind;
