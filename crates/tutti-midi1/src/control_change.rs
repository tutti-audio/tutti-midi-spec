//! Control Change: the controller numbers of Table III, and how a Channel Voice message changes
//! the settings of a channel (MIDI 1.0 Detailed Specification, Control Change and Controller
//! Numbers). The Registered and Non-Registered Parameter Numbers are in
//! [`parameter_number`](crate::parameter_number). See [`ChannelEffect`] for the changes,
//! including the states Reset All Controllers returns.

mod channel_state;
mod number;

pub use channel_state::{ChannelEffect, ChannelModeSetting, ChannelState, StateValue};
pub use number::{ControllerNumber, Stop};
