//! The values the Channel Voice messages carry (M2-104 sections 7.3, 7.4 and
//! 7.4.15, Appendix A): note numbers, velocities, controller numbers and
//! values, pitch bend, Registered and Assigned Controllers, and the Channel
//! Mode messages. The messages are [`midi1::ChannelVoice`](crate::midi1::ChannelVoice)
//! and [`midi2::ChannelVoice`](crate::midi2::ChannelVoice).

mod bank;
mod bend_value;
mod control_value;
mod controller_number;
mod mono_channels;
mod note_number;
mod note_velocity;
mod pitch_bend_sensitivity;
mod reset_all;
mod rpn;

pub use bank::Bank;
pub use bend_value::BendValue;
pub use control_value::ControlValue;
pub use controller_number::ControllerNumber;
pub use mono_channels::MonoChannels;
pub use note_number::{NoteNumber, NoteNumberError};
pub use note_velocity::NoteVelocity;
pub use pitch_bend_sensitivity::{BendCents, PitchBendSensitivity};
pub use reset_all::{ControllerReset, ResetAllControllers};
pub use rpn::{Nrpn, RegisteredData, Rpn};
