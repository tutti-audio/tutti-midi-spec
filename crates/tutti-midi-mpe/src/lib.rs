#![doc = include_str!("../README.md")]
//! MIDI Polyphonic Expression (MPE 1.1, M1-100, RP-053): the zones of an MPE instrument and the
//! MPE Configuration Message that declares them.
//!
//! MPE spreads one instrument's notes across several MIDI 1.0 channels so each note gets its own
//! pitch bend, pressure and timbre, the expression MIDI 1.0 otherwise only has per *channel*. A
//! [`Mpe11Zone`] is one zone (a Lower or an Upper one, [`MpeZone`]) with its Manager Channel's and
//! its Member Channels' bend ranges ([`PitchBendSensitivity`]), [`Mpe11Zones`] the one or two an
//! instrument occupies, [`MpeLayout`] where a zone's channels sit, and [`Mcm`] the MPE
//! Configuration Message (RPN 0/6) that configures or disables a zone. A zone has 1 to 15 Member
//! Channels ([`MemberCount`]); the types admit nothing else, and a persisted zone is read back
//! through the same check.
//!
//! The MIDI-CI MPE Profile (M2-120) has its own zones, channel counts and Channel Response: they
//! are `tutti-midi-profiles`'.
//!
//! These are values: the state that drives a zone from incoming MIDI (which member channel holds
//! which note) belongs to the receiver.
//!
//! [`PitchBendSensitivity`] is the 7.25 fixed-point range of RPN #00/07 (M2-104
//! section 7.4.13), and also the range of RPN #00/00, whose data is whole
//! semitones and cents ([`RegisteredData`](tutti_ump::RegisteredData), M2-104
//! section 7.4.7.1): it converts between the two.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod layout;
mod mcm;
mod mpe11;
mod sensitivity;
#[cfg(test)]
mod testing;

pub use layout::{MemberCount, MpeLayout, MpeZone};
pub use mcm::{Mcm, McmError};
pub use mpe11::{Mpe11Zone, Mpe11Zones, MpeZonesError};
pub use sensitivity::PitchBendSensitivity;
