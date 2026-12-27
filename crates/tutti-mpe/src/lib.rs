//! Lets every finger on a controller bend its own note: MIDI Polyphonic Expression (MPE).
//!
//! Plain MIDI has one pitch bend wheel per *channel* (one of the 16 numbered streams a cable
//! carries), so bending it moves every note on that channel. An MPE controller gives each
//! sounding note a channel of its own. Each note can then have its own pitch bend, pressure and
//! *timbre* (the third direction of movement, often sliding a finger along a key).
//!
//! The channels set aside for this form a *zone*: one *Manager Channel*, for what concerns every
//! note (a sustain pedal, say), and 1 to 15 *Member Channels*, one for each note. With this crate
//! you can set up zones and turn ordinary MIDI 2.0 notes into MPE.
//!
//! # Quick start
//!
//! A zone, and what one of its Member Channels starts with:
//!
//! ```
//! use tutti_mpe::Zones;
//! use tutti_mpe::tutti_midi1::parameter_number::PitchBendSensitivity;
//! use tutti_mpe::tutti_midi1::{MidiChannel, U7};
//! use tutti_mpe::zone::{Configuration, Kind, MemberCount};
//!
//! // One zone: Channel 1 manages, Channels 2 to 8 take the notes. Channels count from 0 here.
//! let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
//! let zones = Zones::from_zone(lower.into());
//!
//! let member = MidiChannel::new(1).unwrap();
//! let zone = zones.zone_of(member).unwrap();
//! assert_eq!(zone.configuration().manager_channel(), MidiChannel::MIN);
//! let range = PitchBendSensitivity::from_semitones(U7::new(48).unwrap());
//! assert_eq!(zone.pitch_bend_sensitivity(member), range);
//! ```
//!
//! To read what an MPE controller plays, use `tutti_general_midi::mpe::Receiver`, with the `mpe`
//! feature of the `tutti-general-midi` crate. To drive an MPE synthesizer, use the
//! `sender::Sender` of this one.
//!
//! # Where to look
//!
//! To describe the zones:
//!
//! - [`zone::Configuration`]: which channels one zone uses.
//! - [`Zone`]: a zone and how far its pitch bend reaches.
//! - [`Zones`]: the one or two zones of an instrument.
//! - [`mcm::Message`]: the message that tells a device to set up a zone.
//!
//! To play and to be played:
//!
//! - `Layout` (feature `layout`): the rules a receiver or a sender works with.
//! - `sender::Sender` (feature `sender`): gives each note a channel of its own, to drive an MPE
//!   synthesizer.
//!
//! MIDI-CI, the MIDI devices' way to negotiate features, has its own MPE Profile with its own
//! zones. [`profile::Zone`] is one of them; the rest of the Profile is in the
//! `tutti-midi-ci-profiles` crate.
//!
//! # Specification
//!
//! The crate follows MPE 1.1, the MIDI Association's M1-100. MPE 1.0 is its RP-053. Section numbers
//! in these pages refer to M1-100 unless they say otherwise. The MIDI-CI MPE Profile is M2-120.
//!
//! # Crate features
//!
//! All are off by default.
//!
//! - `layout`: the `Layout` trait, and the Configuration Message as a Channel Voice message.
//! - `sender`: the `sender` module, and `layout`.
//! - `serde`: `Serialize` and `Deserialize` for the values a project saves (zones and pitch bend
//!   ranges), each checked as it is read back.
//!
//! The other crates whose types appear here are re-exported, such as [`tutti_units`], so your
//! `Cargo.toml` does not have to list them.
//!
//! The crate is `no_std` and needs `alloc`.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[cfg(feature = "layout")]
mod layout;
pub mod mcm;
pub mod profile;
#[cfg(feature = "sender")]
#[cfg_attr(docsrs, doc(cfg(feature = "sender")))]
pub mod sender;
#[cfg(test)]
mod testing;
pub mod zone;
mod zones;

#[cfg(feature = "layout")]
#[cfg_attr(docsrs, doc(cfg(feature = "layout")))]
pub use layout::Layout;
pub use zones::{Zone, Zones};

/// The MIDI 1.0 numbers and messages this crate takes and returns, re-exported.
pub use tutti_midi1;

/// The MIDI 2.0 packets a receiver reads and the sender writes, re-exported.
#[cfg(feature = "layout")]
pub use tutti_ump;

/// The units this crate's methods take and return, re-exported.
pub use tutti_units;

// The README's examples are compiled as tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
