//! The Channel Mode messages (MIDI 1.0 Detailed Specification, Channel Mode Messages, Table IV:
//! controllers 120 to 127): the four modes of a receiver, the channel count of Mono Mode On and
//! the flags a receiver keeps.
//! What Reset All Controllers resets is in [`reset_all_controllers`](crate::reset_all_controllers).

mod mode;
mod number_of_channels;
mod receiver;

pub use mode::Mode;
pub use number_of_channels::NumberOfChannels;
pub use receiver::Receiver;
