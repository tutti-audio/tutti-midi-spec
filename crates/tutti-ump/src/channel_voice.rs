//! The values the MIDI 2.0 Channel Voice messages carry (M2-104 sections 7.4 and 7.4.15,
//! Appendix A): controller and velocity values at 32 and 16 bits, pitch bend, the Program Change
//! bank, and what Reset All Controllers does. The MIDI 1.0 values (note and controller numbers,
//! Registered and Non-Registered Parameter Numbers) are
//! [`tutti_midi1::channel_voice`]; the messages are [`tutti_midi1::channel_voice::ChannelVoice`]
//! and [`midi2::ChannelVoice`](crate::midi2::ChannelVoice).

mod bank;
mod bend_value;
mod control_value;
mod data_words;
mod note_velocity;
mod reset_all;

pub use bank::Bank;
pub use bend_value::BendValue;
pub use control_value::ControlValue;
pub use note_velocity::NoteVelocity;
pub use reset_all::{ControllerReset, ResetAllControllers};
