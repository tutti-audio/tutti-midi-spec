//! Helpers the tutti-midi crates' tests share: MIDI message builders, a collector for
//! a machine's output and a seeded generator. It is a dev-dependency only and never ships.

mod collect;
mod fuzz;
mod midi;

pub use collect::{Collected, collected};
pub use fuzz::{Rng, ci_payload, fixed_seed};
pub use midi::{device_identity_one_byte_manufacturer, ms, note_off, note_on, payload};
