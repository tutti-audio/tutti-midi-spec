//! What a Standard MIDI File track and a Clip File sequence share: a [`Note`]
//! read from a Note On and its Note Off, and the [`OutOfOrderError`] of adding
//! an event before the last one.

pub use crate::ordered::OutOfOrderError;
pub use crate::smf::notes::Note;
