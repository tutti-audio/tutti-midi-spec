//! The MIDI 1.0 Detailed Specification as Rust values: the 7-, 14- and 21-bit data values,
//! the channel, and the messages built from them.
//!
//! For MIDI 2.0 packets (Universal MIDI Packets), see the `tutti-ump` crate, which builds on this one.
//! The crate is `no_std` and does no I/O. Without the `receiver` feature it allocates nothing
//! and needs no `alloc`.
//!
//! # Examples
//!
//! Reading a Note On from bytes, and writing it back:
//!
//! ```
//! use tutti_midi1::{Message, data_format::Parser};
//!
//! let mut parser = Parser::new();
//! let mut messages = parser.push_all(&[0x91, 60, 100]);
//! let Some(Message::ChannelVoice(channel, voice)) = messages.next() else { panic!() };
//! assert_eq!(channel.get(), 1);
//! assert_eq!(voice.to_bytes(channel).as_slice(), [0x91, 60, 100]);
//! ```
//!
//! The root holds what every message carries ([`U7`], [`U14`], [`MidiChannel`]) and the
//! [`Message`] they make. The rest of the crate is in modules, one for each part of the
//! specification:
//!
//! - [`data_types`]: the nibble, the 21- and 28-bit values and [`DataBytes`](data_types::DataBytes).
//! - [`data_format`]: the bytes of a message, System Exclusive between SOX and EOX, and the
//!   reader of a byte stream.
//! - [`channel_voice`]: the Channel Voice messages and note numbers.
//! - [`control_change`]: controller numbers and the changes a message makes to a channel.
//! - [`parameter_number`]: Registered and Non-Registered Parameter Numbers and Data Entry.
//! - [`channel_mode`]: the Channel Mode messages' modes and channel count.
//! - [`reset_all_controllers`]: what Reset All Controllers resets (RP-015).
//! - [`holds`]: what the Damper pedal and Sostenuto keep sounding.
//! - [`receiver`] (the `receiver` feature): which notes of the channels sound, and how each
//!   moves.
//! - [`system`]: System Common and System Real Time.
//! - [`active_sensing`]: how long a receiver waits for the next message.
//! - [`Instant`]: a point in time that the caller reads from its own clock.
//! - [`sysex`]: System Exclusive ids; [`device_inquiry`]: the Identity Reply.
//!
//! # Features
//!
//! - `serde`: `Serialize` and `Deserialize` on the value types; a range-checked one reads
//!   back through its own check.
//! - `receiver`: [`receiver::Receiver`], which needs `alloc`. Only [`receiver::Receiver::new`]
//!   and a clone of a receiver allocate.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

// The README's examples compile.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[cfg(feature = "receiver")]
extern crate alloc;

pub mod active_sensing;
pub mod channel_mode;
pub mod channel_voice;
pub mod control_change;
mod data_bytes;
pub mod data_format;
pub mod data_types;
pub mod device_inquiry;
pub mod holds;
mod instant;
mod message;
mod midi_channel;
pub mod parameter_number;
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub mod receiver;
pub mod reset_all_controllers;
pub mod sysex;
pub mod system;
mod values;

pub use instant::Instant;
pub use message::Message;
pub use midi_channel::MidiChannel;
pub use values::{U7, U14};
