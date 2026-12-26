//! The file header: how the tracks relate and what a tick lasts.
//!
//! SMF 1.0 section 2.1, "Header Chunks".

pub use super::division::{Division, FrameRate, TicksPerFrame, TicksPerQuarterNote};
pub use super::format::{FirstTrack, Format, Pattern};
pub use super::kind::UnknownFormat;
