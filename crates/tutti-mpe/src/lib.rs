#![doc = include_str!("../README.md")]
//! Types for MIDI Polyphonic Expression (MPE) 1.1 (M1-100, MIDI Association RP-053): the zones
//! that divide the 16 MIDI channels among notes, the message that sets them up, the receiver of
//! the notes in them and the sender that puts notes there.
//!
//! In MPE, each sounding note gets its own channel so it can have its own pitch bend, pressure
//! and timbre, which MIDI 1.0 otherwise only has per *channel*. A zone is a Manager Channel
//! (channel 1 for the Lower Zone, 16 for the Upper Zone) and 1 to 15 Member Channels beside it. A
//! [`Zone`] is one zone ([`zone::Configuration`]: a Lower or an Upper one, [`zone::Kind`], with its
//! Member Channels) with its Manager Channel's and its Member Channels' Pitch Bend Sensitivities
//! ([`PitchBendSensitivity`](tutti_midi1::parameter_number::PitchBendSensitivity)), [`Zones`] the
//! one or two an instrument occupies, and [`mcm::Message`] the MPE Configuration Message (RPN 0/6) that
//! configures or deactivates a zone. A zone has 1 to 15 Member Channels ([`zone::MemberCount`]); the types
//! admit nothing else, and a persisted zone is read back through the same check.
//!
//! A [`mcm::Message`] converts to and from the three values an MPE Configuration Message is made of: the
//! channel it is sent on, the parameter number (RPN 0/6) and its data (`(MidiChannel, Rpn,
//! DataEntry)`). This crate does not read them from a stream. From MIDI 1.0 bytes, collect
//! the Control Change messages 101 and 100 (the parameter number) and 6 (the data MSB) that
//! `tutti-midi1` parses; from a UMP stream, take them from a Registered Controller message of
//! `tutti-ump`.
//!
//! The MIDI-CI MPE Profile (M2-120) has its own zones, channel counts and Channel Response, in the
//! `tutti-midi-ci-profiles` crate. What this crate shares with it is [`profile::Zone`], the channels
//! of one such zone.
//!
//! With the `receiver` feature, which brings in `tutti-ump`, [`receiver::Receiver`] applies the
//! zones to what arrives: which notes each message reaches, and the pitch, pressure and third
//! dimension of every note.
//!
//! With the `sender` feature, which brings in `tutti-ump`, [`sender::Sender`] makes MPE of MIDI
//! 2.0 input: it gives each note a Member Channel ([`sender::MemberChoice`], by default
//! [`sender::LeastActive`], or [`sender::IdleLongest`]) and sends that note's pitch, pressure and third dimension there.
//!
//! Both work over a `Layout`, the zones and the rules of their specification. Without either
//! feature the crate takes only `tutti-midi1` and `tutti-units`.
//!
//! The MPE defaults of the Pitch Bend Sensitivities, 2 and 48 semitones, are
//! [`Zone::MANAGER_CHANNEL_DEFAULT`] and [`Zone::MEMBER_CHANNEL_DEFAULT`].

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[cfg(any(feature = "receiver", feature = "sender"))]
mod layout;
pub mod mcm;
pub mod profile;
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub mod receiver;
#[cfg(feature = "sender")]
#[cfg_attr(docsrs, doc(cfg(feature = "sender")))]
pub mod sender;
#[cfg(test)]
mod testing;
pub mod zone;
mod zones;

#[cfg(any(feature = "receiver", feature = "sender"))]
#[cfg_attr(docsrs, doc(cfg(any(feature = "receiver", feature = "sender"))))]
pub use layout::Layout;
pub use zones::{Zone, Zones};
