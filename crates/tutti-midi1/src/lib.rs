//! Read and write MIDI 1.0 messages, the bytes that keyboards and other instruments send.
//!
//! A keyboard tells a computer "this key went down, this hard". This crate turns those bytes into
//! Rust values and back, following the MIDI 1.0 Detailed Specification.
//!
//! It does no input or output: you bring the bytes from your port or file.
//!
//! # Quick start
//!
//! Reading a key press, then writing it back:
//!
//! ```
//! use tutti_midi1::{Message, channel_voice, data_format::Parser};
//!
//! // Three bytes: "key down" on the second channel, middle C (60), velocity 100.
//! let mut parser = Parser::new();
//! let message = parser.push_all(&[0x91, 60, 100]).next();
//! let Some(Message::ChannelVoice(channel, voice)) = message else { panic!() };
//!
//! assert_eq!(channel.one_based(), 2);
//! assert_eq!(voice.started_note().map(|note| note.get()), Some(60));
//! assert_eq!(voice.to_bytes(channel).as_slice(), [0x91, 60, 100]);
//! ```
//!
//! # What should you use?
//!
//! To read and write bytes:
//!
//! - [`data_format::Parser`] turns a stream of bytes into [`Message`]s.
//! - [`channel_voice`] has the messages about playing: notes, pedals, pitch bend.
//! - [`system`] has the clock, start and stop messages.
//! - [`sysex`] has System Exclusive, the messages a manufacturer defines.
//! - [`device_inquiry`] reads a device's reply to "who are you?".
//!
//! To act on what arrives:
//!
//! - `receiver` keeps track of which notes should sound (a crate feature).
//! - [`holds`] decides what the pedals keep sounding for one note.
//! - [`active_sensing`] notices that a cable was pulled.
//!
//! To work with controllers and their numbers:
//!
//! - [`control_change`] names the controllers, the knobs and pedals.
//! - [`parameter_number`] reads settings such as the pitch bend range.
//! - [`channel_mode`] and [`reset_all_controllers`] cover the channel-wide commands.
//!
//! # Numbers on the wire
//!
//! A MIDI data byte has only 7 usable bits, so most values run from 0 to 127. That is [`U7`], and
//! [`U14`] is two of them. A [`MidiChannel`] is one of 16.
//!
//! Wider numbers are in [`data_types`].
//!
//! # Time
//!
//! The crate reads no clock. Where something waits, you pass the current time as an [`Instant`].
//!
//! # Crate features
//!
//! - `receiver`: `receiver::Receiver`. It needs `alloc`, and allocates only when a receiver is
//!   built or cloned.
//! - `serde`: `Serialize` and `Deserialize` on the value types. A range-checked one is checked
//!   again when read.
//!
//! The other crates whose types appear here are re-exported, such as [`tutti_units`], so your
//! `Cargo.toml` does not have to list them.
//!
//! The crate is `no_std`. Without `receiver` it needs no `alloc`. For MIDI 2.0 packets, see the
//! `tutti-ump` crate, which builds on this one.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

// The README's examples are compiled as tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[cfg(feature = "receiver")]
extern crate alloc;

pub mod active_sensing;
pub mod channel_mode;
pub mod channel_voice;
pub mod clock;
pub mod control_change;
mod data_bytes;
pub mod data_format;
pub mod data_types;
pub mod device_inquiry;
mod frame_clock;
pub mod holds;
mod instant;
pub mod merge;
mod message;
mod midi_channel;
pub mod parameter_number;
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub mod receiver;
pub mod reset_all_controllers;
pub mod sysex;
pub mod system;
pub mod transport;
mod values;

pub use frame_clock::FrameClock;
pub use instant::Instant;
pub use message::Message;
pub use midi_channel::MidiChannel;
pub use values::{U7, U14};

/// bytemuck, whose plain-data traits this crate's numbers implement, re-exported.
pub use bytemuck;

/// The [`Slot`](tutti_midi_set::Slot) trait that lets this crate's numbers go in a set,
/// re-exported.
pub use tutti_midi_set;

/// The [`Note`](tutti_music::Note) a key number converts to and from, re-exported.
pub use tutti_music;

/// The units this crate's methods take and return, re-exported.
pub use tutti_units;
