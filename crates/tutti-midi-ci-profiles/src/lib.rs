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
//! | Default Control Change Mapping | M2-113 | [`DefaultCcLevel`], [`SuggestedCc`] | none | none |
//! | General MIDI 2 Function Block | M2-118 | [`gm2::FunctionBlock`] | none | none |
//! | General MIDI 2 Single Channel | M2-119 | [`gm2::SingleChannel`] | none | none |
//! | MPE | M2-120 | [`mpe::Zone`], [`ZoneSet`] | [`mpe::Features`], [`ChannelResponse`] | [`mpe_rule::Rule`] |
//! | Drawbar Organ | M2-121 | [`drawbar_organ::Level`], [`Drawbar`] | [`drawbar_organ::Features`] | none |
//! | Rotary Speaker | M2-122 | [`rotary_speaker::Profile`], [`rotary_speaker::Control`] | none | none |
//! | Note On Orchestral Articulation | M2-123 | [`NoteArticulation`], [`Articulation`] | [`orchestral_articulation::Details`], [`CustomSounds`] | none |
//! | Default Drum Note Map | M2-125 | [`drum_note_map::Level`], [`drum_note_map::Instrument`] | [`drum_note_map::Features`] | none |
//!
//! Each Profile type gives its Profile Id, and `is_enabled_on` tells whether a peer has it enabled
//! (see [`common::Spec`] and [`common::Levels`]). [`ProfileDetails::decode`] reads a Profile
//! Details Reply of any of them, from its Profile Id and Inquiry Target.
//!
//! For MPE, [`mpe_rule::Rule`] is a [`tutti_midi_ci::profile_configuration::rule::Rule`] that refuses to enable
//! zones that share a Channel (M2-120 §3.4), and [`mpe_zones`] reads the zones a peer has
//! enabled. [`mpe::Routing`] says what the Profile requires of each kind of message on each
//! Channel (M2-120 §4, Table 15), [`mpe::ControlTracker`] keeps the expression values a new note
//! starts from, and [`mpe::Zone`] holds the Pitch Bend equations of Appendix C.
//!
//! [`ModeMessage`] and [`ModeResponse`] are the Channel Mode messages and the response a
//! Profile states for each (M2-121 §5.1.4, M2-125 §5.3).
//!
//! The Profile Configuration messages and the state machines that send them are in
//! `tutti-midi-ci`.
//!
//! # Examples
//!
//! A device offers the Rotary Speaker Profile on Channel 1, and a peer asks which Profiles it
//! has. The Profile type then says whether the peer's answer enabled it on a Channel. The
//! messages between the two are carried as bytes, as a transport would.
//!
//! ```
//! use std::time::Duration;
//! use tutti_midi_ci::Action;
//! use tutti_midi_ci::device::Device;
//! use tutti_midi_ci::header::DeviceId;
//! use tutti_midi_ci::message::Message;
//! use tutti_midi_ci::profile_configuration::NumberOfChannels;
//! use tutti_midi_ci::profile_configuration::initiator;
//! use tutti_midi_ci::profile_configuration::initiator::Initiator;
//! use tutti_midi_ci::profile_configuration::responder::SupportedProfiles;
//! use tutti_midi_ci::profile_configuration::responder::SupportedProfile;
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci::discovery::Categories;
//! use tutti_midi_ci_profiles::common::Spec;
//! use tutti_midi_ci_profiles::rotary_speaker;
//! use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
//! use tutti_midi1::sysex::ManufacturerId;
//! use tutti_midi1::{MidiChannel, U7};
//! use tutti_ump::Instant;
//!
//! fn u7(n: u8) -> U7 {
//!     U7::new(n).unwrap()
//! }
//! let identity = IdentityReply {
//!     manufacturer: ManufacturerId::try_from([u7(0), u7(0x21), u7(0x09)]).unwrap(),
//!     family_code: [u7(1), u7(2)],
//!     family_member_code: [u7(3), u7(4)],
//!     software_revision_level: SoftwareRevisionLevel::from([u7(5), u7(6), u7(7), u7(8)]),
//! };
//! let builder = Device::builder(identity, ReceivableMaximumSysExMessageSize::new(512).unwrap(), 8)
//!     .categories(Categories::PROFILE_CONFIGURATION);
//! let random = |mut seed: u32| {
//!     move || {
//!         seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
//!         seed
//!     }
//! };
//! let across = |message: &Message| Message::decode(message.encode().payload());
//! let now = Instant::from_micros(0);
//!
//! // The responding device offers the Profile, enabled, on Channel 1.
//! let channel = MidiChannel::new(0).unwrap();
//! let one = NumberOfChannels::new(1).unwrap();
//! let offer = SupportedProfiles::try_from(vec![(
//!     DeviceId::Channel(channel),
//!     rotary_speaker::Profile::PROFILE,
//!     SupportedProfile::new(one).enabled(one),
//! )])
//! .unwrap();
//! let mut sink = Vec::new();
//! let mut responder = builder.clone().start(random(2), now, &mut sink);
//! responder.supported_profiles(&offer, &mut sink);
//!
//! // The asking device is any other MUID; it asks which Profiles the responder has.
//! let mut out = Vec::new();
//! let mut initiator = Initiator::new(
//!     builder.start(random(1), now, &mut sink).muid(),
//!     responder.muid(),
//!     Duration::from_secs(1),
//!     now,
//!     &mut out,
//! );
//! let mut answers = Vec::new();
//! responder.on_message(&across(out[0].message().unwrap()), now, &mut answers);
//! for answer in answers.iter().filter_map(Action::message) {
//!     let mut events: Vec<Action<initiator::Event>> = Vec::new();
//!     initiator.on_message(&across(answer), now, &mut events);
//! }
//!
//! let table = initiator.table();
//! assert!(rotary_speaker::Profile::is_enabled_on(table, channel));
//! assert!(!rotary_speaker::Profile::is_enabled_on(table, MidiChannel::new(1).unwrap()));
//! ```
//!
//! Decoders reject reserved values rather than passing them on. The one exception is the
//! reserved stroke direction in an orchestral Note On, which is kept so that a program that
//! forwards the message can write it back unchanged.
//!
//! The Default Control Change Mapping table is data you can look up directly:
//!
//! ```
//! use tutti_midi_ci_profiles::{CcFunction, SuggestedCc};
//! use tutti_midi1::control_change::ControllerNumber;
//!
//! let pan = SuggestedCc::from(ControllerNumber::PAN);
//! assert_eq!(pan.function(), CcFunction::Pan);
//! ```

#![forbid(unsafe_code)]

pub mod common;
mod curve;
mod data;
mod default_cc;
pub mod drawbar_organ;
pub mod drum_note_map;
pub mod gm2;
pub mod mode;
pub mod mpe;
pub mod mpe_rule;
pub mod orchestral_articulation;
pub mod profile_details;
pub mod rotary_speaker;
mod two_state;

pub use curve::{send_level, volume_gain};
pub use data::DataError;
pub use default_cc::{CcFunction, CcPart, CcReset, CcValue, DefaultCcLevel, SuggestedCc};
pub use drawbar_organ::{
    Drawbar, ORGAN_HIGHEST_NOTE, ORGAN_LOWEST_NOTE, ORGAN_REFERENCE_NOTE, VibratoChorus,
};
pub use drum_note_map::MutuallyExclusiveSet;
pub use orchestral_articulation::{
    Articulation, Classification, ColorSound, CoreSound, CustomClassification, CustomSounds,
    DeclaredEnding, EffectSound, GestureSound, IntervallicTrill, MuteAmount, MuteError,
    MuteMessage, MuteState, MuteType, MuteTypeError, NoteArticulation, NoteEnding,
    NoteOffArticulation, ORCHESTRAL_MUTE_AMOUNT, ORCHESTRAL_MUTE_TYPE, PlayingPosition, RunSound,
    SameNoteSound, ShortSound, Sound, SoundSet, StringAssignment, Stroke, SubclassCounts,
    VariationCount,
};

pub use mode::{ModeEffect, ModeMessage, ModeResponse};
pub use mpe::{
    ChannelResponse, ControllerSupport, NoteStart, PitchBendSupport, Requirement, ZoneSet,
    ZoneSetError, Zoned,
};
pub use mpe_rule::{EnabledMpeZones, mpe_zones, strict_mpe_zones};

pub use profile_details::ProfileDetails;

pub use two_state::{SwitchMeaning, TwoState};
