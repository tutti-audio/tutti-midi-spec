#![doc = include_str!("../README.md")]
//!
//! Use `tutti-midi-ci` to discover a peer and enable a Profile on it, and this crate to read
//! what the Profile defines. The crate holds the typed definitions of the standard Profiles:
//! their Profile Ids, the controls they assign, the data of their Profile Details Replies and,
//! for MPE, the rule that zones share no Channel. It changes no sound: your program binds the
//! controls to its own parameters.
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
//! | Default Drum Note Map | M2-125 | [`drum_note_map::Level`], [`drum_note_map::Sound`] | [`drum_note_map::Features`] | none |
//!
//! Each Profile type gives its Profile Id, and `is_enabled_on` tells whether a peer has it enabled
//! (see [`common::Profile`] and [`common::Levels`]). [`profile_details::Reply::decode`] reads a Profile
//! Details Reply of any of them, from its Profile Id and Inquiry Target.
//!
//! For MPE, [`mpe::OverlappingChannels`] is a [`tutti_midi_ci::profile_configuration::rule::Rule`] that refuses
//! to enable zones that share a Channel (M2-120 §3.4), and [`mpe::enabled_zones`] reads the zones
//! a peer has enabled. [`mpe::MessagesUsed`] says what the Profile requires of each kind of message on each
//! Channel (M2-120 §4, Table 15), [`mpe::ControlTracker`] keeps the expression values a new note
//! starts from, and [`mpe::Zone`] holds the Pitch Bend equations of Appendix C. A
//! [`tutti_mpe::receiver::Receiver`] over an [`mpe::ZoneSet`] applies these rules to the notes it
//! receives.
//!
//! [`channel_mode::Message`] and [`channel_mode::Response`] are the Channel Mode messages and the response a
//! Profile states for each (M2-121 §5.1.4, M2-125 §5.3).
//!
//! The Profile Configuration messages and the state machines that send them are in
//! `tutti-midi-ci`.
//!
//! # Examples
//!
//! Decoders reject reserved values rather than passing them on. The one exception is the
//! reserved stroke direction in an orchestral Note On, which is kept so that a program that
//! forwards the message can write it back unchanged.
//!
//! The Default Control Change Mapping table is data you can look up directly:
//!
//! ```
//! use tutti_midi_ci_profiles::default_control_change_mapping::{Destination, Function};
//! use tutti_midi1::control_change::ControllerNumber;
//!
//! let pan = Destination::from(ControllerNumber::PAN);
//! assert_eq!(pan.function(), Function::Pan);
//! ```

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
