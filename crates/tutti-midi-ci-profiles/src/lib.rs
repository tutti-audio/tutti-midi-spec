#![doc = include_str!("../README.md")]
//! The individual MIDI-CI Profile specifications over `tutti-midi-ci`, and nothing else: what
//! each Profile defines on top of Profile Configuration (M2-102).
//!
//! [`SuggestedCc`] is the table of the Default Control Change Mapping Profile (M2-113), the
//! functions it suggests for each Control Change. The Default Drum Note Map
//! ([`drum_note_map::Instrument`], M2-125), Drawbar Organ ([`Drawbar`], M2-121) and Rotary Speaker
//! ([`rotary_speaker::Control`], M2-122) Profiles are the same kind of table, [`gm2::FunctionBlock`] and
//! [`gm2::SingleChannel`] say whether a peer has General MIDI 2 enabled (M2-118, M2-119), and the
//! Note On Orchestral Articulation Profile (M2-123) is [`Articulation`] and its types.
//! [`ProfileDetails`] reads the Profile Details Reply of the Profiles here.
//!
//! The MIDI-CI MPE Profile (M2-120) is [`mpe::Zone`], [`ZoneSet`], [`mpe::Features`] and
//! [`mpe::Expression`] over the pitch bend sensitivity of `tutti-ump`; [`mpe_rule::Rule`] is the
//! [`profile_rule::Rule`](tutti_midi_ci::profile_rule::Rule) that holds a device's enabled zones to share no
//! Channel (M2-120 §3.4), and [`mpe_zones`] reads the zones a peer's table has enabled.
//! [`mpe::Routing`] is what the Profile asks of a message by the Channel it is on (M2-120 §4,
//! Table 15), [`mpe::ControlTracker`] keeps the expression values a note starts from, and
//! [`mpe::Zone`] holds the Pitch Bend equations of Appendix C.
//!
//! [`ModeMessage`] and [`ModeResponse`] are the Channel Mode messages and the response a Profile
//! states for each (M2-121 §5.1.4, M2-125 §5.3).
//!
//! These are values over a Profile Id's table: the Profile Configuration messages and their
//! state machines are `tutti-midi-ci`'s.
//!
//! # One shape for every Profile
//!
//! A Profile here is a type with its Profile Id, its Details and Specific Data codec where its
//! specification defines one, and its rule where it has one:
//!
//! - **The Profile Id** is [`profile::Spec::PROFILE`] for a Profile of one Id, and a Profile whose
//!   Id carries its Level is a [`profile::Levels`] enum ([`DefaultCcLevel`], [`drawbar_organ::Level`],
//!   [`drum_note_map::Level`]) with [`profile`](profile::Levels::profile) per Level. Both give
//!   `enabled_at` and `enabled_on` over a [`profile_initiator::Table`](tutti_midi_ci::profile_initiator::Table).
//! - **The Details and Specific Data** are `INQUIRY_TARGET`, `DATA_LEN`, `from_data` and `to_data` over the data bytes, through
//!   the one bitmap codec for a bitmap, and a [`DataError`] that says what is wrong with data that
//!   is not the Profile's; [`ProfileDetails::decode`] picks the codec from the Profile Id and the
//!   Inquiry Target.
//! - **The rule** is a [`profile_rule::Rule`](tutti_midi_ci::profile_rule::Rule), which a device asks before it
//!   enables the Profile; only the MPE Profile ([`mpe_rule::Rule`]) has one.
//!
//! A reader here refuses a reserved Classification, Subclass, bit or controller number instead of
//! keeping it (a reserved stroke is kept, as a [`Field`](tutti_ump::reserved::Field)): a forwarder holds the
//! original `Attribute` or `tutti_ump::midi2::ChannelVoice` it read from.
//!
//! Where a Profile differs, and why:
//!
//! - [`gm2::FunctionBlock`] is on a whole Function Block, so its address is
//!   [`ADDRESS`](gm2::FunctionBlock::ADDRESS) and its `enabled_on` takes no Channel.
//! - [`DefaultCcLevel`], [`drawbar_organ::Level`] and [`drum_note_map::Level`] have several Levels because their
//!   specifications define several Profile Ids.
//! - [`NoteArticulation`] has two Details targets (features, and the custom sounds) and no Profile
//!   Specific Data message, because the articulation rides each Note On's attribute.
//! - [`mpe::Zone`] spans a Manager and Member Channels, so it has the Number of Channels of
//!   Set Profile On in its [`tutti_mpe::zone::Span`], the Profile Specific Data message
//!   [`ChannelResponse`], and the rule that zones share no Channel.
//! - [`rotary_speaker::Profile`], [`gm2::SingleChannel`] and the two-state switches have no Details: their
//!   specifications define none.

#![forbid(unsafe_code)]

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
pub mod profile;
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
