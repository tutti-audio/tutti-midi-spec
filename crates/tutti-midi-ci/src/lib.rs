//! Lets two connected MIDI instruments introduce themselves and ask what the other can do.
//!
//! This is MIDI-CI (Capability Inquiry), part of MIDI 2.0. A keyboard and a synthesizer are
//! plugged into each other. Each says who it is. Then one asks the other what it supports, and
//! turns some of it on.
//!
//! This crate builds and reads those messages, and keeps track of each conversation. It sends
//! nothing and reads no clock: you carry each message to the other device, and you pass in the
//! time.
//!
//! # Quick start
//!
//! Each device runs a [`Device`], which needs to know who it is. Its *identity* is the maker,
//! model and software version:
//!
//! ```
//! use tutti_midi_ci::Device;
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci::tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
//! use tutti_midi_ci::tutti_midi1::sysex::ManufacturerId;
//! use tutti_midi_ci::tutti_midi1::{U7, U14};
//!
//! let zero = U7::MIN;
//! let identity = IdentityReply {
//!     // `7D` is the manufacturer id set aside for tests and education.
//!     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
//!     family_code: U14::MIN,
//!     family_member_code: U14::MIN,
//!     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
//! };
//! // The longest message it can take in, and how many other devices it keeps track of.
//! let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
//! let builder = Device::builder(identity, size, 8);
//! ```
//!
//! Starting a device makes it announce itself. The announcement is called *Discovery*. Every
//! call hands you [`Action`]s: messages to send, and events to note.
//!
//! ```
//! use tutti_midi_ci::Action;
//! use tutti_midi_ci::device::{Device, Event};
//! use tutti_midi_ci::message::Message;
//! use tutti_ump::Instant;
//! # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
//! # use tutti_midi1::sysex::ManufacturerId;
//! # use tutti_midi1::{U7, U14};
//! # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! # let zero = U7::MIN;
//! # let identity = IdentityReply {
//! #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
//! #     family_code: U14::MIN,
//! #     family_member_code: U14::MIN,
//! #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
//! # };
//! # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
//! # let builder = Device::builder(identity, size, 8);
//!
//! // Each device picks a random 28-bit address, its MUID. Use a real random source;
//! // counting is only good enough for an example.
//! let numbers = |mut n: u32| move || { n += 1; n };
//! let now = Instant::from_micros(0);
//!
//! let mut from_keyboard = Vec::new();
//! let mut keyboard = builder.clone().start(numbers(100), now, &mut from_keyboard);
//! let mut synth = builder.start(numbers(200), now, &mut Vec::new());
//!
//! // Carry a message across: to bytes, as a cable would, and back.
//! let carry = |message: &Message| Message::decode(message.encode().payload());
//!
//! // The keyboard's Discovery reaches the synth, which replies...
//! let hello = from_keyboard.iter().find_map(Action::message).unwrap();
//! let mut from_synth = Vec::new();
//! synth.on_message(&carry(hello), now, &mut from_synth);
//!
//! // ...and the Reply tells the keyboard that the synth is there.
//! let reply = from_synth.iter().find_map(Action::message).unwrap();
//! let mut events = Vec::new();
//! keyboard.on_message(&carry(reply), now, &mut events);
//! assert_eq!(events, [Action::Event(Event::Discovered(synth.muid()))]);
//! ```
//!
//! # What to ask next
//!
//! Once a device is found, the other one can ask about three things. Each has its own type
//! that does the asking:
//!
//! - **Profiles** are agreed ways of behaving, such as "I act as a drawbar organ". To list and
//!   switch them, use [`profile_configuration::initiator::Initiator`].
//! - **Process Inquiry** asks for the current state: which controllers are set, which notes
//!   sound. Use [`process_inquiry::Initiator`].
//! - **Property Exchange** reads and changes settings, written as JSON text. The messages are
//!   in [`property_exchange`]. The crate
//!   `tutti-midi-ci-pe` runs those conversations.
//!
//! The device that asks is the *Initiator*. The one that answers is the *Responder*. A
//! [`Device`] answers Discovery and Profile questions itself.
//!
//! # Which type do you need?
//!
//! **To find other devices and answer them**, use [`Device`].
//!
//! **To offer Profiles**, list them in a
//! [`SupportedProfiles`](profile_configuration::responder::SupportedProfiles) and give it to the
//! device. A [`Rule`](profile_configuration::rule::Rule) can forbid combinations.
//!
//! **To turn messages into bytes and back**, use [`Message`].
//!
//! **To address a device**, use a [`Muid`], or
//! [`header::Destination`] for "everyone".
//!
//! **To write your own test against these types**, see the `testing` feature below.
//!
//! # Sending and receiving bytes
//!
//! A MIDI-CI message travels inside a System Exclusive message, MIDI's envelope for data of
//! any length. It works over a MIDI 1.0 cable and over MIDI 2.0 packets.
//!
//! [`Message::encode`](message::Message::encode) returns the bytes between the `F0` and `F7`
//! that delimit the envelope:
//!
//! ```text
//!   7E <device_id> 0D <sub_id2> <ci_ver> <src_muid:4> <dst_muid:4> <body...>
//! ```
//!
//! To send them as MIDI 2.0 packets, call
//! [`Payload::packets`](message::Payload::packets). To send them on a MIDI 1.0 cable, frame them
//! with `tutti_midi1::data_format::system_exclusive`.
//!
//! To read one, pass what `tutti_ump::sysex7::Assembler` collected to
//! [`Message::decode`](message::Message::decode). A message it cannot read comes back as a
//! [`NotUnderstood`](message::NotUnderstood), from which you can send a NAK, a refusal
//! (M2-101 §5.3, §5.11).
//!
//! # Time
//!
//! The types that wait for a reply take the time as a [`tutti_ump::Instant`] from your own
//! clock. Their `deadline` method says when to call `on_timeout`.
//!
//! # Profiles themselves
//!
//! This crate switches Profiles on and off. What each one means is in
//! `tutti-midi-ci-profiles`.
//!
//! # Crate features
//!
//! - `testing` (off by default): fixed addresses and message builders for tests of code that
//!   uses this crate.
//! - `receiver` (off by default): `process_inquiry::ReportResponder`, which answers a MIDI
//!   Message Report from the state of a
//!   [`tutti-midi-receiver`](https://docs.rs/tutti-midi-receiver), re-exported as
//!   `tutti_midi_receiver`.
//!
//! The other crates whose types appear here are re-exported, such as [`tutti_units`], so your
//! `Cargo.toml` does not have to list them.
//!
//! The crate is `no_std` with `alloc` and has no `unsafe` code.
#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod ack;
pub mod action;
pub mod device;
pub mod discovery;
pub mod escape;
pub mod handshake;
pub mod header;
pub mod link;
pub mod management;
pub mod message;
pub mod nak;
pub mod process_inquiry;
pub mod profile_configuration;
pub mod property_exchange;
mod read;
pub mod seven_bit;
pub mod timeout;

pub use action::Action;
pub use device::Device;
pub use header::Muid;
pub use message::Message;

/// The receiver whose state a report is read from, re-exported.
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub use tutti_midi_receiver;

/// The MIDI 1.0 numbers and identity this crate's messages carry, re-exported.
pub use tutti_midi1;

/// The [`Slot`](tutti_midi_set::Slot) trait that lets this crate's numbers go in a set,
/// re-exported.
pub use tutti_midi_set;

/// The groups, product instance ids and packets this crate takes and returns, re-exported.
pub use tutti_ump;

/// The units this crate's methods take and return, re-exported.
pub use tutti_units;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
