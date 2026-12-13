//! The MIDI 1.0 Detailed Specification as Rust values: the 7-, 14- and 21-bit data values,
//! the channel, and the messages built from them.
//!
//! It holds no UMP: `tutti-ump` carries these values in packets and depends on this crate.
//! The crate is `no_std`, allocates nothing and does no I/O.
//!
//! # Examples
//!
//! Reading a Note On from bytes, and writing it back:
//!
//! ```
//! use tutti_midi1::{Message, wire::Parser};
//!
//! let mut parser = Parser::new();
//! let mut messages = parser.push_all(&[0x91, 60, 100]);
//! let Some(Message::ChannelVoice(channel, voice)) = messages.next() else { panic!() };
//! assert_eq!(channel.get(), 1);
//! assert_eq!(voice.to_bytes(channel).as_slice(), [0x91, 60, 100]);
//! ```
//!
//! The root holds the values every message carries ([`U4`], [`U7`], [`U14`], [`U21`], [`U28`], [`MidiChannel`])
//! and [`Septets`], a number in a run of data bytes.
//! Each part of the specification is a module named for it, and an item never repeats its
//! module's name:
//!
//! - [`channel_voice`]: the Channel Voice messages and note numbers.
//! - [`controller`]: controller numbers, RPN and NRPN.
//! - [`channel_mode`]: the Channel Mode messages' parameters.
//! - [`system`]: System Common and System Real Time.
//! - [`sysex`]: System Exclusive ids; [`identity`]: the Device Identity.
//! - [`wire`]: the bytes of a message and SysEx framing.
//!
//! # Features
//!
//! - `serde`: `Serialize` and `Deserialize` on the value types; a range-checked one reads
//!   back through its own check.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

pub mod channel_mode;
pub mod channel_voice;
pub mod controller;
pub mod identity;
mod message;
mod midi_channel;
mod septets;
pub mod sysex;
pub mod system;
mod values;
pub mod wire;

pub use message::Message;
pub use midi_channel::MidiChannel;
pub use septets::Septets;
pub use values::{U4, U7, U14, U21, U28};
