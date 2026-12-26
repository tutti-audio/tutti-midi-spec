//! Lets every finger on a controller bend its own note: MIDI Polyphonic Expression (MPE).
//!
//! Plain MIDI has one pitch bend wheel per *channel* (one of the 16 numbered streams a cable
//! carries), so bending it moves every note on that channel. An MPE controller gives each
//! sounding note a channel of its own. Each note can then have its own pitch bend, pressure and
//! *timbre* (the third direction of movement, often sliding a finger along a key).
//!
//! The channels set aside for this form a *zone*: one *Manager Channel*, for what concerns every
//! note (a sustain pedal, say), and 1 to 15 *Member Channels*, one for each note. With this crate
//! you can set up zones, read what an MPE controller plays, and turn ordinary MIDI 2.0 notes into
//! MPE.
//!
//! # Quick start
//!
//! A controller bends one note and leaves the other alone. This needs the `receiver` feature:
//!
//! ```
//! use core::num::NonZeroUsize;
//! use tutti_mpe::Zones;
//! use tutti_mpe::receiver::Receiver;
//! use tutti_mpe::tutti_midi1::MidiChannel;
//! use tutti_mpe::tutti_midi1::channel_voice::NoteNumber;
//! use tutti_mpe::tutti_ump::Group;
//! use tutti_mpe::tutti_ump::midi2::{Attribute, BendValue, ChannelVoice};
//! use tutti_mpe::zone::{Configuration, Kind, MemberCount};
//!
//! // One zone: Channel 1 manages, Channels 2 to 8 take the notes.
//! let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
//! let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
//! receiver.set_layout(Some(Zones::from_zone(lower.into())));
//!
//! // Two notes, each on its own channel. Channels count from 0 here.
//! let (first, second) = (MidiChannel::new(1).unwrap(), MidiChannel::new(2).unwrap());
//! receiver.start(first, NoteNumber::new(60).unwrap(), Attribute::NoAttributeData, 1);
//! receiver.start(second, NoteNumber::new(64).unwrap(), Attribute::NoAttributeData, 2);
//!
//! // Bend the first note's channel all the way up: 48 semitones by default.
//! receiver.receive(first, ChannelVoice::PitchBend(BendValue::MAX));
//!
//! let pitch = |id| receiver.expression(id).unwrap().pitch.to_semitones().get();
//! assert_eq!(pitch(1), 108.0);
//! assert_eq!(pitch(2), 64.0);
//! ```
//!
//! The numbers 1 and 2 passed to `start` are yours: they name the notes, for example the voices
//! of your synthesizer.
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
//! - `receiver::Receiver` (feature `receiver`): reads what an MPE controller sends, and gives the
//!   pitch, pressure and timbre of every note.
//! - `sender::Sender` (feature `sender`): gives each note a channel of its own, to drive an MPE
//!   synthesizer.
//!
//! MIDI-CI, the MIDI devices' way to negotiate features, has its own MPE Profile with its own
//! zones. [`profile::Zone`] is one of them; the rest of the Profile is in the
//! `tutti-midi-ci-profiles` crate.
//!
//! # Specification
//!
//! The crate follows MPE 1.1, the MIDI Association's M1-100. MPE 1.0 is its RP-053. Section
//! numbers in these pages refer to M1-100 unless they say otherwise. The MIDI-CI MPE Profile is M2-120.
//!
//! # Crate features
//!
//! All are off by default.
//!
//! - `receiver`: the `receiver` module.
//! - `sender`: the `sender` module.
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

/// The MIDI 1.0 numbers and messages this crate takes and returns, re-exported.
pub use tutti_midi1;

/// The MIDI 2.0 packets the receiver reads and the sender writes, re-exported.
#[cfg(any(feature = "receiver", feature = "sender"))]
pub use tutti_ump;

/// The units this crate's methods take and return, re-exported.
pub use tutti_units;

// The README's examples are compiled as tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
