//! The MIDI 1.0 Detailed Specification as Rust values: the 7-, 14- and 21-bit data values,
//! the channel, and the messages built from them.
//!
//! It holds no UMP: `tutti-ump` carries these values in packets and depends on this crate.
//! The crate is `no_std`, allocates nothing and does no I/O.
//!
//! # Features
//!
//! - `serde`: `Serialize` and `Deserialize` on the value types; a range-checked one reads
//!   back through its own check.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

mod midi_channel;
mod values;

pub use midi_channel::MidiChannel;
pub use values::{U7, U14, U21};
