//! MIDI Time Code, as the MIDI 1.0 Detailed Specification defines it (page 53, table T-9): the frame rate its two-bit code names, the Quarter Frames of
//! a cycle, and the position they and the Full Message state.

pub mod cueing;
mod quarter_frame;
mod rate;
mod time_code;
pub mod user_bits;

pub use quarter_frame::QuarterFrameCycle;
pub use rate::{Rate, RateError};
pub use time_code::{Labels, TimeCode, TimeCodeError};

/// A message of MIDI Time Code's Real Time group (`7F`, sub-ID#1 `01`).
///
/// Specification: M1 p.53 and Table VIIa (T-9), sub-ID#1 `01`; RP-004 sections "Full Message" and "User Bits Message".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// The Full Message (`01 01`, M1 p.53 and T-9): a whole SMPTE position in one message.
    FullMessage(TimeCode),
    /// The User Bits message (`01 02`).
    UserBits(user_bits::UserBits),
}
