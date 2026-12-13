#![doc = include_str!("../README.md")]
//! MIDI Polyphonic Expression (MPE 1.1, M1-100, RP-053): the zones of an MPE instrument and the
//! MPE Configuration Message that declares them.
//!
//! MPE spreads one instrument's notes across several MIDI 1.0 channels so each note gets its own
//! pitch bend, pressure and timbre, the expression MIDI 1.0 otherwise only has per *channel*. A
//! [`Mpe11Zone`] is one zone ([`zone::Layout`]: a Lower or an Upper one, [`zone::Side`], with its
//! Member Channels) with its Manager Channel's and its Member Channels' Pitch Bend Sensitivities
//! ([`PitchBendSensitivity`](tutti_midi1::channel_mode::PitchBendSensitivity)), [`Mpe11Zones`] the
//! one or two an instrument occupies, and [`Mcm`] the MPE Configuration Message (RPN 0/6) that
//! configures or deactivates a zone. A zone has 1 to 15 Member Channels ([`MemberCount`]); the types
//! admit nothing else, and a persisted zone is read back through the same check.
//!
//! The crate depends on `tutti-midi1` only: [`Mcm`] is built from and written to the RPN triple
//! `(MidiChannel, Rpn, RegisteredData)`, which a MIDI 1.0 stream reaches through midi1's RPN
//! reader and a UMP stream through its Registered Controller.
//!
//! The MIDI-CI MPE Profile (M2-120) has its own zones, channel counts and Channel Response: they
//! are `tutti-midi-ci-profiles`'.
//!
//! These are values: the state that drives a zone from incoming MIDI (which member channel holds
//! which note) belongs to the receiver.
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
