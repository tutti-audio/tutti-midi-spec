//! The header chunk of a Standard MIDI File: its format, the number of track
//! chunks and the division (SMF 1.0 section 2.1, "Header Chunks").

pub use super::division::{Division, FrameRate, TicksPerFrame, TicksPerQuarterNote};
pub use super::format::{FirstTrack, Format, Pattern};
pub use super::kind::UnknownFormat;
