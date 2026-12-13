//! Helpers the tutti-midi crates' tests share: MIDI message builders and a bounded
//! `block_on`. It is a dev-dependency only and never ships.

mod block_on;
mod collect;
mod fuzz;
mod midi;

pub use block_on::block_on_within;
pub use collect::{Collected, collected};
pub use fuzz::{Rng, ci_payload};
pub use midi::{device_identity_one_byte_manufacturer, ms, note_off, note_on, payload};
