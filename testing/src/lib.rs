//! Helpers shared by the tests of the tutti-midi crates: builders for MIDI messages, a way to
//! collect the actions of the state-machine types, a comparison of two chases, and a fixed-seed proptest configuration. Not
//! published.

mod chase;
mod collect;
mod midi;
mod robust;

pub use chase::assert_only_controllers_added;
pub use collect::{Collected, collected};
pub use midi::{device_identity_one_byte_manufacturer, millis, note_off, note_on, payload};
pub use robust::{ci_payload, fixed_seed};
