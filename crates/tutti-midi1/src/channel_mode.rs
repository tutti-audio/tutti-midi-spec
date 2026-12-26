//! The Channel Mode messages: how a device listens (MIDI 1.0 Detailed Specification, Table IV,
//! controllers 120 to 127).
//!
//! A device listens in one of four *modes*, made of two switches: Omni (listen to every channel)
//! and Poly or Mono (many notes at once, or one). What Reset All Controllers resets is in
//! [`reset_all_controllers`](crate::reset_all_controllers).

mod command;
mod mode;
mod number_of_channels;
mod receiver;
mod transmitter;

pub use command::{Command, Instrument, MonoWithOmniOn};
pub use mode::Mode;
pub use number_of_channels::NumberOfChannels;
pub use receiver::Receiver;
pub use transmitter::{NoVoice, Transmitter};
