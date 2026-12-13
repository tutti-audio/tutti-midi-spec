//! Control Change controller numbers, Registered and Non-Registered Parameter Numbers, and how a
//! Channel Voice message changes the settings of a channel (MIDI 1.0 Detailed Specification,
//! Control Change Messages and Registered and Non-Registered Parameter Numbers). See
//! [`ChannelEffect`] for the changes, including the states Reset All Controllers returns.

mod channel_state;
mod number;
mod parameter_number;

pub use channel_state::{ChannelEffect, ChannelModeSetting, ChannelState, StateValue};
pub use number::ControllerNumber;
pub use parameter_number::{Nrpn, RegisteredData, Rpn};
