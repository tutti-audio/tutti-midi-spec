#![doc = include_str!("../README.md")]
//! MIDI-CI lets two MIDI devices discover each other before either knows what the
//! other speaks. It is **not** a UMP message type: a CI message is a byte payload
//! carried inside a System Exclusive message (sub-ID#1 `0x0D`), so it travels over MIDI 1.0
//! bytes and over SysEx7 packets alike. The payload has this layout:
//!
//! ```text
//!   7E <device_id> 0D <sub_id2> <ci_ver> <src_muid:4> <dst_muid:4> <body...>
//! ```
//!
//! [`message::Message::encode`] returns those bytes (without `F0` and `F7`) as a
//! [`message::Payload`]. To send them, frame them with `data_format::system_exclusive`
//! from the `tutti-midi1` crate for a MIDI 1.0 byte stream, or cut them into SysEx7 packets with
//! [`message::Payload::packets`]. To read a message, pass the payload that a
//! `tutti_ump::sysex7::Assembler` completes to [`message::Message::decode`]; it takes a
//! `tutti_ump::sysex7::Payload`, which cannot hold a byte with its top bit set. A message
//! the codec cannot read comes back as an [`message::NotUnderstood`] that keeps what its header said, so
//! you can address the NAK that M2-101 §5.3 and §5.11 require.
//!
//! [`Message`] only converts between bytes and values; it keeps no state
//! and sends nothing. [`Device`] tracks one conversation. The types here
//! that wait for a reply take the current time as an argument, a [`tutti_ump::Instant`],
//! and report when they next need to be called with `deadline`. Create instants from
//! whatever clock your program uses. The crate is `no_std` with `alloc`.
//!
//! The Profile Configuration mechanism is here; what each Profile defines (the Default
//! Control Change Mapping, GM2, Drawbar Organ, Rotary Speaker, Default Drum Note Map, Orchestral
//! Articulation and MPE Profiles) is `tutti-midi-ci-profiles`'. A device asks a [`profile_configuration::rule::Rule`]
//! before it enables a Profile, which a Profile's crate supplies.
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

#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
