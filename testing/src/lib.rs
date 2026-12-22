//! Helpers shared by the tests of the tutti-midi crates: builders for MIDI messages, a way to
//! collect the actions of the state-machine types, and a fixed-seed proptest configuration. Not
//! published.

mod collect;
mod midi;
mod robust;

pub use collect::{Collected, collected};
pub use midi::{device_identity_one_byte_manufacturer, millis, note_off, note_on, payload};
pub use robust::{ci_payload, fixed_seed};
