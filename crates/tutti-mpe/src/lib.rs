#![doc = include_str!("../README.md")]
//! Types for MIDI Polyphonic Expression (MPE) 1.1 (M1-100, MIDI Association RP-053): the zones
//! that divide the 16 MIDI channels among notes, and the message that sets them up.
//!
//! In MPE, each sounding note gets its own channel so it can have its own pitch bend, pressure
//! and timbre, which MIDI 1.0 otherwise only has per *channel*. A zone is a Manager Channel
//! (channel 1 for the Lower Zone, 16 for the Upper Zone) and 1 to 15 Member Channels beside it. A
//! [`Mpe11Zone`] is one zone ([`zone::Layout`]: a Lower or an Upper one, [`zone::Side`], with its
//! Member Channels) with its Manager Channel's and its Member Channels' Pitch Bend Sensitivities
//! ([`PitchBendSensitivity`](tutti_midi1::channel_mode::PitchBendSensitivity)), [`Mpe11Zones`] the
//! one or two an instrument occupies, and [`Mcm`] the MPE Configuration Message (RPN 0/6) that
//! configures or deactivates a zone. A zone has 1 to 15 Member Channels ([`MemberCount`]); the types
//! admit nothing else, and a persisted zone is read back through the same check.
//!
//! An [`Mcm`] converts to and from the three values an MPE Configuration Message is made of: the
//! channel it is sent on, the parameter number (RPN 0/6) and its data (`(MidiChannel, Rpn,
//! RegisteredData)`). This crate does not read them from a stream. From MIDI 1.0 bytes, collect
//! the Control Change messages 101 and 100 (the parameter number) and 6 (the data MSB) that
//! `tutti-midi1` parses; from a UMP stream, take them from a Registered Controller message of
//! `tutti-ump`.
//!
//! The MIDI-CI MPE Profile (M2-120) has its own zones, channel counts and Channel Response, in the
//! `tutti-midi-ci-profiles` crate. What this crate shares with it is [`zone::Span`], the channels
//! of one such zone.
//!
//! This crate only describes zones; assigning notes to Member Channels is left to the receiver.
//!
//! The MPE defaults of the Pitch Bend Sensitivities, 2 and 48 semitones, are
//! [`Mpe11Zone::MANAGER_DEFAULT`] and [`Mpe11Zone::MEMBER_DEFAULT`].

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod mcm;
mod member_count;
mod mpe11;
#[cfg(test)]
mod testing;
pub mod zone;

pub use mcm::Mcm;
pub use member_count::MemberCount;
pub use mpe11::{Mpe11Zone, Mpe11Zones};
