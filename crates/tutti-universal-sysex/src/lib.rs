//! Read and write the MIDI messages every maker shares: timecode, tuning, tape transport control,
//! sample dumps and more.
//!
//! *System Exclusive* (SysEx) is MIDI's way to send data longer than a note or a knob movement. A
//! SysEx message is a string of bytes between `F0` and `F7`. Most are private to one manufacturer.
//! The *Universal* ones are different: every maker shares their meaning. With this crate you can
//! turn such a message into a typed value, and a value back into bytes.
//!
//! # Quick start
//!
//! Writing a "master volume" message, and reading it back:
//!
//! ```
//! use tutti_universal_sysex::tutti_midi1::U14;
//! use tutti_universal_sysex::universal::RealTime;
//! use tutti_universal_sysex::{Addressed, Read, Recipient, Universal, device_control, read};
//!
//! // "Master volume to full", for every device that hears it.
//! let message = Addressed {
//!     device_id: Recipient::AllCall,
//!     message: Universal::RealTime(RealTime::DeviceControl(
//!         device_control::Message::MasterVolume(U14::MAX),
//!     )),
//! };
//!
//! // Writing gives the bytes that go between F0 and F7.
//! let payload = message.payload();
//! let bytes: Vec<u8> = payload.as_slice().iter().map(|byte| byte.get()).collect();
//! assert_eq!(bytes, [0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F]);
//!
//! // Reading the whole message gives the same value back.
//! let wire = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
//! let sysex = tutti_universal_sysex::tutti_ump::sysex7::Message::try_from(&wire[..]).unwrap();
//! assert_eq!(read(sysex), Read::Universal(message));
//! ```
//!
//! A message is addressed to one device, by its number, or to all of them
//! ([`Recipient::AllCall`]).
//!
//! # Where to look
//!
//! To read and write:
//!
//! - [`read()`](fn@read) takes one whole message and returns a [`Read`].
//! - [`universal::Reader`] reads from a stream of MIDI 2.0 packets, and keeps the messages for your
//!   device.
//! - [`Addressed::payload`] writes a message.
//!
//! The messages are the variants of [`Universal`]. To find the module by what you want to do:
//!
//! To set up and tune a synthesizer:
//!
//! - [`device_control`]: master volume, balance and tuning.
//! - [`tuning`]: the MIDI Tuning Standard, for scales other than equal temperament.
//! - [`gm`]: General MIDI on and off.
//! - [`general_information`]: ask a device what it is.
//! - [`controller_destination_setting`], [`key_based_instrument_control`],
//!   [`scalable_polyphony`] and [`dls`]: finer control of an instrument's sounds.
//!
//! To keep machines in time and run a show:
//!
//! - [`mtc`]: MIDI Time Code, the position of a tape or film.
//! - [`machine_control`]: play, stop and record on a tape machine or recorder.
//! - [`show_control`]: cue lights, sound and stage effects.
//! - [`notation_information`]: bar numbers and time signatures.
//! - [`visual_control`] and [`mobile_phone_control`]: video effects, and phones.
//!
//! To move files:
//!
//! - [`sample_dump`]: send a sampler's recorded sound.
//! - [`file_dump`] and [`file_reference`]: send a file, or point to one.
//! - [`dumps`]: run the whole handshake of a sample or file dump, at either end.
//!
//! With the `receiver` feature, `receiver::Receiver` applies tuning messages to the notes that are
//! playing.
//!
//! # Messages that are not sent
//!
//! A *Machine Control response* comes only from a device. [`read()`](fn@read) gives it as
//! [`Read::MachineControlResponse`], with its
//! [`InformationField`](machine_control::InformationField)s and the device they are from.
//!
//! # Specifications
//!
//! The MIDI 1.0 Detailed Specification (cited as M1), MIDI Time Code (RP-004), MIDI Machine Control
//! (RP-013), the MIDI Tuning Updated Specification (CA-020, CA-021, CA-025), MIDI Show Control
//! 1.1.1, the Sample Dump extensions (CA-019) and General MIDI 2 (section 4.9).
//!
//! # Crate features
//!
//! - `receiver` (off by default): `receiver::Receiver`.
//! - `serde` (off by default): `Serialize` and `Deserialize` for the values a project saves: time
//!   codes, frame rates, tuning values, the capacity of a tuning store and who a message is for.
//!
//! The other crates whose types appear here are re-exported, such as [`tutti_units`], so your
//! `Cargo.toml` does not have to list them.
//!
//! The crate is `no_std` and needs `alloc`. Reading a message, writing one and feeding a
//! [`universal::Reader`] do not allocate. Creating a `Reader` allocates its buffer once, and
//! turning a `tuning::KeyTable` or `tuning::KeyChanges` into a `Vec` (their `serde` form)
//! allocates.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod bits;
pub mod controller_destination_setting;
pub mod device_control;
mod device_id;
pub mod dls;
pub mod dumps;
pub mod file_dump;
pub mod file_reference;
pub mod general_information;
pub mod gm;
mod grammar;
mod inline_list;
pub mod key_based_instrument_control;
pub mod machine_control;
pub mod mobile_phone_control;
pub mod mtc;
pub mod notation_information;
mod read;
#[cfg(feature = "receiver")]
pub mod receiver;
pub mod sample_dump;
pub mod scalable_polyphony;
pub mod show_control;
pub mod tuning;
pub mod universal;
pub mod visual_control;

pub use device_id::{DeviceId, Recipient};
pub use universal::{Addressed, Read, Universal, read};

/// The MIDI 1.0 numbers and messages this crate takes and returns, re-exported.
pub use tutti_midi1;

/// The sets of channels and notes this crate takes and returns, re-exported.
pub use tutti_midi_set;

/// The pitch classes and SMPTE timecode this crate takes and returns, re-exported.
pub use tutti_music;

/// The MIDI 2.0 packets and groups this crate reads and writes, re-exported.
pub use tutti_ump;

/// The Channel Voice receiver this crate's receiver is built on, re-exported.
#[cfg(feature = "receiver")]
pub use tutti_midi_receiver;

/// The units this crate's methods take and return, re-exported.
pub use tutti_units;

// The README's examples are compiled as tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
