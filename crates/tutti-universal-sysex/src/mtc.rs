//! MIDI Time Code (M1 p.53, T-9): the frame rate its two-bit code names, the Quarter Frames of
//! a cycle, and the position they and the Full Message state.

pub mod cueing;
mod quarter_frame;
mod rate;
mod time_code;
pub mod user_bits;

pub use quarter_frame::QuarterFrameCycle;
pub use rate::{MtcRate, MtcRateError};
pub use time_code::{MtcLabels, MtcTimeCode};
