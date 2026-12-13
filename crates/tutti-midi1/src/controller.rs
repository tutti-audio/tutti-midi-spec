//! The MIDI 1.0 controllers (MIDI 1.0 Detailed Specification, Control Change Messages and
//! Registered and Non-Registered Parameter Numbers): the controller numbers and their named
//! constants, the RPN and NRPN a Data Entry addresses, and what a Channel Voice message does to
//! the state of its channel ([`ChannelEffect`], with the states Reset All Controllers returns).

mod channel_state;
mod number;
mod parameter_number;

pub use channel_state::{ChannelEffect, ChannelState, Mode, StateValue};
pub use number::ControllerNumber;
pub use parameter_number::{Nrpn, RegisteredData, Rpn};
