//! Build and read MIDI messages, both MIDI 1.0 and MIDI 2.0, as Rust values.
//!
//! MIDI is how a keyboard tells a computer that you pressed a note. This crate works with the
//! *Universal MIDI Packet* (UMP), the form MIDI 2.0 gives every message: one to four 32-bit
//! words. You can make and decode packets, convert between MIDI 1.0 and 2.0, and put long
//! messages back together.
//!
//! # Quick start
//!
//! A note is pressed. The message says which note (60 is middle C) and its *velocity* (how hard
//! the key was struck). It also says on which of 16 *channels* it plays:
//!
//! ```
//! use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
//! use tutti_ump::midi2::{ChannelVoice, Velocity};
//! use tutti_ump::{Message, Ump};
//!
//! let middle_c = NoteNumber::new(60).unwrap();
//! let pressed = Message::midi2(
//!     MidiChannel::MIN, // the first channel
//!     ChannelVoice::note_on(middle_c, Velocity::new(0x8000)), // half of the top velocity
//! );
//!
//! // The sender turns the message into a packet of two words.
//! let packet = Ump::from(pressed);
//! assert_eq!(packet.words(), [0x4090_3C00, 0x8000_0000]);
//!
//! // The receiver turns the words back into the message.
//! assert_eq!(packet.decode(), Ok(pressed));
//! ```
//!
//! To take a message apart, match on it:
//!
//! ```
//! use tutti_ump::midi2::ChannelVoice;
//! use tutti_ump::{Message, Ump};
//!
//! let packet = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
//! let Ok(Message::Midi2ChannelVoice(address, ChannelVoice::NoteOn { note, velocity, .. })) =
//!     packet.decode()
//! else {
//!     unreachable!()
//! };
//! assert_eq!((address.channel.get(), note.get(), velocity.get()), (0, 60, 0x8000));
//! ```
//!
//! # Which type do you need?
//!
//! **To handle packets**, use [`Ump`] for one packet and [`Message`] for what it says.
//! [`packets`] cuts a buffer of many packets into single ones.
//!
//! **To say where a message goes**, use a [`Group`] (one of 16 virtual cables) and a
//! [`MidiChannel`](crate::midi1::MidiChannel). An [`Address`] is the pair.
//!
//! **To play and control sound**, see [`midi2`] for MIDI 2.0 notes, controllers and pitch bend.
//! The MIDI 1.0 forms are [`crate::midi1::channel_voice::Message`], and clock, start and stop are
//! [`crate::midi1::system::Message`].
//!
//! **To talk to old MIDI 1.0 gear**, read and write its bytes with [`byte_stream`]. Convert
//! between the two versions with [`Message::to_midi2`], [`Message::to_midi1`] or a
//! [`translation::Translator`].
//!
//! **To send or receive long messages**, use [`sysex7`] or [`sysex8`] for System Exclusive (a
//! maker's own data) and [`mixed_data_set`] for large files. Tempo, key and lyrics are in
//! [`flex`]. The [`assembler`] module says how the pieces are joined.
//!
//! **To find out what a device can do**, see [`stream`], [`discovery`] and [`function_block`]
//! (the parts a device is divided into). [`retry`] says how long to wait for an answer.
//!
//! **To track what a receiver is doing**, see [`controller_state`] (knobs, wheels and pedals),
//! [`per_note`] (controllers of a single note) and `receiver` (which notes are sounding).
//!
//! **For the smaller parts**, [`utility`] has timestamps, and [`soundfont_nrpn`] has the
//! controller sequence that SoundFont files use. [`reserved`] and [`unicode`] hold types that
//! several messages share. [`Instant`] is a point in time, for code that waits for a reply.
//!
//! # Unknown and reserved values
//!
//! The MIDI specification leaves room for later additions, and this crate passes them through.
//! A field with a *reserved* value (one not yet given a meaning) decodes and keeps the number.
//! A packet that is no message at all comes back as [`Unknown`], with its words.
//!
//! [`Ump::decode`] has the rules, including when a packet re-encodes to exactly the same words.
//!
//! # Messages are plain values
//!
//! A [`Message`] is `Copy` and borrows nothing, so you can store it or send it to another
//! thread. Each field has its own type, so a channel cannot be passed where a Group goes.
//!
//! For a number type, `new` returns `None` when the number is out of range, also in a `const`.
//! `masked` is the one constructor that cuts the extra bits off instead.
//!
//! # Re-exported crates
//!
//! `tutti_ump::midi1` is the `tutti-midi1` crate, with the MIDI 1.0 values and messages.
//! [`tutti_units`] and [`tutti_music`] supply types such as `Bpm`, `Seconds` and `Note`. Use
//! them through this crate so that the versions always agree.
//! [`tutti_midi_set`] holds the sets of channels and notes, and [`bytemuck`] has the plain-data
//! traits that [`Ump`] implements.
//!
//! # Allocation
//!
//! Decoding, encoding and joining pieces never allocate. These do:
//!
//! - Creating a [`sysex7::Assembler`] with `boxed`, a [`byte_stream::Writer`], a
//!   [`midi2::Tracker`], a [`per_note::PerNoteState`] or a `receiver::Receiver`, each when it is
//!   made. Cloning either of the last two allocates again.
//! - The `String` conversions of [`stream::Name`] and [`stream::ProductInstanceId`].
//! - Checking that a [`stream::Name`] is in Unicode Normalization Form C (M2-104 section 1.8),
//!   for text with more than four combining marks.
//! - With `serde`, saving and loading a [`discovery::Endpoint`] or a [`function_block::Block`].
//!
//! # Crate features
//!
//! - `serde`: `Serialize` and `Deserialize` for the value types a stored [`Message`] can contain,
//!   and for [`Ump`] as its four words. A range-checked field is checked again when read. A
//!   [`discovery::Endpoint`] is saved as the arguments of its builder, and reading it runs the
//!   builder, which checks the values.
//! - `receiver`: the `receiver` module. It turns on `tutti-midi1`'s `receiver` feature.
//!
//! The crate is `no_std` (with `alloc`), does no input or output and has no `unsafe` code. The
//! format is the MIDI Association's specification M2-104.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

// The README's examples compile.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

extern crate alloc;

mod address;
pub mod assembler;
pub mod byte_stream;
mod codec;
pub mod controller_state;
pub mod discovery;
pub mod flex;
mod form;
pub mod function_block;
pub mod jitter_reduction;
mod message;
mod midi1_messages;
pub mod midi2;
pub mod mixed_data_set;
mod note_message;
pub mod per_note;
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub mod receiver;
pub mod reserved;
pub mod retry;
mod scale;
pub mod sender;
pub mod soundfont_nrpn;
pub mod stream;
pub mod sysex7;
pub mod sysex8;
pub mod translation;
pub mod ump;
pub mod unicode;
pub mod utility;

pub use tutti_midi1 as midi1;
pub use tutti_music;
pub use tutti_units;

pub use address::{Address, Group};
pub use form::Form;
pub use message::{Message, Unknown};
pub use midi1_messages::Midi1Messages;
pub use tutti_midi1::Instant;
pub use ump::{MessageType, Ump, packets};

/// bytemuck, whose plain-data traits [`Ump`] implements, re-exported.
pub use bytemuck;

/// The sets of channels, groups and notes this crate takes and returns, re-exported.
pub use tutti_midi_set;
