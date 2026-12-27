//! Control Change: the knobs, sliders and pedals, and what they change on a channel.
//!
//! See [`ControllerNumber`] for the numbers (MIDI 1.0 Table III), and [`ChannelEffect`] for what a
//! message does to a channel, including what Reset All Controllers returns. Parameter numbers,
//! registered and not, are in [`parameter_number`](crate::parameter_number).

mod channel_state;
mod number;
mod variation;

pub use channel_state::{ChannelEffect, ChannelModeSetting, ChannelState, StateValue};
pub use number::{ControllerNumber, Stop};
pub use variation::{switch_level, switch_position};
