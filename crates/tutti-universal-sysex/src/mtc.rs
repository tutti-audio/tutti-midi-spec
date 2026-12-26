//! MIDI Time Code (MTC): where a tape or film is, as hours, minutes, seconds and frames.
//!
//! Studio and film machines mark time with *SMPTE time code*, a position such as 01:02:03:04
//! (hours, minutes, seconds, frames). MTC sends that position over MIDI, so that a sequencer can
//! follow a tape or video.
//!
//! There are two ways to send it. While the tape rolls, eight small *Quarter Frame* messages carry
//! it in pieces ([`QuarterFrameCycle`]). To jump somewhere, one *Full Message* carries it all
//! ([`Message::FullMessage`]). Cueing messages, which ask for an action at a time, are in
//! [`cueing`].
//!
//! [`Generator`] sends the time code of a position that moves, and [`Follower`] follows the time
//! code of another device.
//!
//! Specification: the MIDI 1.0 Detailed Specification page 53, table T-9, and RP-004.

mod cue_list;
pub mod cueing;
mod follower;
mod generator;
mod quarter_frame;
mod rate;
mod time_code;
pub mod user_bits;

pub use cue_list::{CueList, CueListFull, Fired, Listing, Received};
pub use follower::{Direction, Event, Follower, FollowerCounts, Moment};
pub use generator::{Due, Generator};
pub use quarter_frame::QuarterFrameCycle;
pub use rate::{Rate, RateError};
pub use time_code::{Labels, TimeCode, TimeCodeError};

/// A Real Time MTC message (`7F`, sub-ID#1 `01`): a whole position, or user bits.
///
/// # Examples
///
/// A Full Message saying the tape is at 01:02:03:04, at 25 frames per second:
///
/// ```
/// use tutti_universal_sysex::mtc::{self, Labels, Rate, TimeCode};
/// use tutti_universal_sysex::universal::RealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let labels = Labels { hours: 1, minutes: 2, seconds: 3, frames: 4 };
/// let position = TimeCode::new(Rate::Fps25, labels).unwrap();
/// let jump = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::FullMessage(position))),
/// };
/// let bytes: Vec<u8> = jump.payload().as_slice().iter().map(|byte| byte.get()).collect();
/// assert_eq!(bytes, [0x7F, 0x7F, 0x01, 0x01, 0x21, 2, 3, 4]); // 0x21: rate 25, hour 1
/// ```
///
/// Specification: M1 p.53 and Table VIIa (T-9), sub-ID#1 `01`; RP-004 sections "Full Message" and
/// "User Bits Message".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// The Full Message (`01 01`, M1 p.53 and T-9): a whole position in one message.
    FullMessage(TimeCode),
    /// 32 bits of the user's own data that travel with time code (User Bits, `01 02`).
    UserBits(user_bits::UserBits),
}
