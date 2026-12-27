//! Use the standard MIDI Profiles, such as organ, drum kit and per-note expression.
//!
//! MIDI says which notes to play, but not what a knob or a key should do. A *Profile* is an agreed
//! answer for one kind of instrument, so that two devices need no setup by hand. The MIDI-CI
//! messages that turn Profiles on are in `tutti-midi-ci`. This crate says what each standard
//! Profile means: its Id, the controls it assigns and what a device can say it has.
//!
//! # Examples
//!
//! Looking up what a knob number does under the Default Control Change Mapping Profile:
//!
//! ```
//! use tutti_midi_ci_profiles::default_control_change_mapping::{Destination, Function};
//! use tutti_midi_ci_profiles::tutti_midi1::control_change::ControllerNumber;
//!
//! let pan = Destination::from(ControllerNumber::PAN);
//! assert_eq!(pan.function(), Function::Pan);
//! ```
//!
//! Asking whether another device has a Profile on is shown on
//! [`common::Profile`], and in the README.
//!
//! # The Profiles
//!
//! Each is named with its MIDI Association document, `M2-` and a number.
//!
//! | Profile | Specification | Type | Details and Specific Data | Rule |
//! | --- | --- | --- | --- | --- |
//! | Default Control Change Mapping | M2-113 | [`default_control_change_mapping::Level`], [`default_control_change_mapping::Destination`] | none | none |
//! | General MIDI 2 Function Block | M2-118 | [`gm2::FunctionBlock`] | none | none |
//! | General MIDI 2 Single Channel | M2-119 | [`gm2::SingleChannel`] | none | none |
//! | MPE | M2-120 | [`mpe::Zone`], [`mpe::ZoneSet`] | [`mpe::Features`], [`mpe::ChannelResponse`] | [`mpe::OverlappingChannels`] |
//! | Drawbar Organ | M2-121 | [`drawbar_organ::Level`], [`drawbar_organ::Drawbar`] | [`drawbar_organ::Features`] | none |
//! | Rotary Speaker | M2-122 | [`rotary_speaker::Profile`], [`rotary_speaker::RegisteredController`] | none | none |
//! | Note On Orchestral Articulation | M2-123 | [`note_on_orchestral_articulation::NoteOn`], [`note_on_orchestral_articulation::Articulation`] | [`note_on_orchestral_articulation::OptionalFeaturesSupported`], [`note_on_orchestral_articulation::ManufacturerSpecificSounds`] | none |
//! | Default Drum Note Map | M2-125 | [`drum_note_map::Level`], [`Sound`](tutti_general_midi::percussion::Sound) | [`drum_note_map::Features`] | none |
//!
//! # Which type do you need?
//!
//! **Is it switched on?**
//!
//! - [`common::Profile`] and [`common::Levels`]: `is_enabled_on` and `enabled_level_on`.
//!
//! **What can the other device do?**
//!
//! - [`profile_details::Reply::decode`] reads its answer about a Profile's details.
//!
//! **MPE**
//!
//! - [`mpe::enabled_zones`] reads the zones another device has on. [`mpe::OverlappingChannels`]
//!   refuses zones that share a Channel (M2-120 section 3.4), as a
//!   [`Rule`](tutti_midi_ci::profile_configuration::rule::Rule).
//! - [`mpe::MessagesUsed`] says what is asked of each kind of message on each Channel (Table 15).
//! - [`mpe::ControlTracker`] keeps the values a new note starts from, and [`mpe::Zone`] has the
//!   Pitch Bend equations (Appendix C).
//! - `tutti_general_midi::mpe::Receiver` over an [`mpe::ZoneSet`] applies these rules to the
//!   notes it receives, with the `mpe` feature of `tutti-general-midi`.
//!
//! **Channel Mode messages**
//!
//! - [`channel_mode::Message`] and [`channel_mode::Response`]: what a Profile does on each (M2-121
//!   section 5.1.4, M2-125 section 5.3).
//!
//! # Unused values
//!
//! Reading refuses a value that a specification keeps unused. The one exception is the unused
//! stroke direction of an orchestral Note On, which is kept so that a program passing the message
//! on can write it back unchanged.
//!
//! # Crate features
//!
//! - `serde`: `Serialize` and `Deserialize` for the MPE zones and features, each checked as it is
//!   read.
//!
//! The other crates whose types appear here are re-exported, such as [`tutti_units`], so your
//! `Cargo.toml` does not have to list them.
//!
//! The crate is `no_std` (with `alloc`).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod channel_mode;
pub mod common;
mod curve;
mod data;
pub mod default_control_change_mapping;
pub mod drawbar_organ;
pub mod drum_note_map;
pub mod gm2;
pub mod mpe;
pub mod note_on_orchestral_articulation;
pub mod profile_details;
pub mod rotary_speaker;
pub mod two_state;

/// The General MIDI channel roles a profile names, re-exported.
pub use tutti_general_midi;

/// The MIDI 1.0 numbers and messages this crate takes and returns, re-exported.
pub use tutti_midi1;

/// The receiver whose Reset All Controllers lists the Profiles give, re-exported.
pub use tutti_midi_receiver;

/// The MIDI-CI values that profile messages carry, re-exported.
pub use tutti_midi_ci;

/// The sets of channels and notes this crate takes and returns, re-exported.
pub use tutti_midi_set;

/// The MPE zones and messages of the MPE profile, re-exported.
pub use tutti_mpe;

/// The MIDI 2.0 values and messages this crate takes and returns, re-exported.
pub use tutti_ump;

/// The units this crate's methods take and return, re-exported.
pub use tutti_units;

/// The Universal System Exclusive values a profile takes, re-exported.
pub use tutti_universal_sysex;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
