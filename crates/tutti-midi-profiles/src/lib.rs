#![doc = include_str!("../README.md")]
//! The individual MIDI-CI Profile specifications over `tutti-midi-ci`, and nothing else: what
//! each Profile defines on top of Profile Configuration (M2-102).
//!
//! [`SuggestedCc`] is the table of the Default Control Change Mapping Profile (M2-113), the
//! functions it suggests for each Control Change. The Default Drum Note Map
//! ([`DrumInstrument`], M2-125), Drawbar Organ ([`Drawbar`], M2-121) and Rotary Speaker
//! ([`RotaryControl`], M2-122) Profiles are the same kind of table, [`Gm2FunctionBlock`] and
//! [`Gm2SingleChannel`] say whether a peer has General MIDI 2 enabled (M2-118, M2-119), and the
//! Note On Orchestral Articulation Profile (M2-123) is [`Articulation`] and its types.
//! [`ProfileDetails`] reads the Profile Details Reply of the Profiles here.
//!
//! The MIDI-CI MPE Profile (M2-120) is [`ProfileZone`], [`ProfileZones`], [`MpeFeatures`] and
//! [`MpeExpression`] over the pitch bend sensitivity of `tutti-midi-mpe`; [`MpeProfileRule`] is the
//! [`ProfileRule`](tutti_midi_ci::ProfileRule) that holds a device's enabled zones to share no
//! Channel (M2-120 §3.4), and [`mpe_zones`] reads the zones a peer's table has enabled.
//!
//! These are values over a Profile Id's table: the Profile Configuration messages and their
//! state machines are `tutti-midi-ci`'s.
//!
//! # One shape for every Profile
//!
//! A Profile here is a type with its Profile Id, its Details and Specific Data codec where its
//! specification defines one, and its rule where it has one:
//!
//! - **The Profile Id** is [`ProfileSpec::PROFILE`] for a Profile of one Id, and a Profile whose
//!   Id carries its Level is a [`ProfileLevel`] enum ([`DefaultCcLevel`], [`OrganLevel`],
//!   [`DrumNoteMapLevel`]) with [`profile`](ProfileLevel::profile) per Level. Both give
//!   `enabled_at` and `enabled_on` over a [`ProfileTable`](tutti_midi_ci::ProfileTable).
//! - **The Details and Specific Data** are `from_data` and `to_data` over the data bytes, through
//!   the one bitmap codec for a bitmap, and a [`DataError`] that says what is wrong with data that
//!   is not the Profile's; [`ProfileDetails::decode`] picks the codec from the Profile Id and the
//!   Inquiry Target.
//! - **The rule** is a [`ProfileRule`](tutti_midi_ci::ProfileRule), which a device asks before it
//!   enables the Profile; only the MPE Profile ([`MpeProfileRule`]) has one.
//!
//! Where a Profile differs, and why:
//!
//! - [`Gm2FunctionBlock`] is on a whole Function Block, so its address is
//!   [`ADDRESS`](Gm2FunctionBlock::ADDRESS) and its `enabled_on` takes no Channel.
//! - [`DefaultCcLevel`], [`OrganLevel`] and [`DrumNoteMapLevel`] have several Levels because their
//!   specifications define several Profile Ids.
//! - [`NoteArticulation`] has two Details targets (features, and the custom sounds) and no Profile
//!   Specific Data message, because the articulation rides each Note On's attribute.
//! - [`ProfileZone`] spans a Manager and Member Channels, so it has the Number of Channels of
//!   Set Profile On in its [`MpeZoneSpan`], the Profile Specific Data message
//!   [`ChannelResponse`], and the rule that zones share no Channel.
//! - [`RotarySpeaker`], [`Gm2SingleChannel`] and the two-state switches have no Details: their
//!   specifications define none.

#![forbid(unsafe_code)]

mod articulation;
mod curve;
mod data;
mod default_cc;
mod drawbar;
mod drum_map;
mod gm2;
mod mpe;
mod mpe_rule;
mod profile;
mod profile_details;
mod rotary;
mod two_state;

pub use articulation::{
    Articulation, ArticulationDetails, ArticulationDetailsError, ArticulationError,
    ArticulationFeatures, Classification, ColorSound, CoreSound, CustomClassification,
    CustomSounds, EffectSound, GestureSound, IntervallicTrill, MuteAmount, MuteError, MuteMessage,
    MuteState, MuteType, MuteTypeError, NoteArticulation, NoteEnding, NoteOffArticulation,
    ORCHESTRAL_MUTE_AMOUNT, ORCHESTRAL_MUTE_TYPE, PlayingPosition, ReleaseTime, RunSound,
    SameNoteSound, ShortSound, Sound, SoundSet, StringAssignment, Stroke, SubclassCounts,
    VariationCount,
};
pub use curve::{send_level, volume_gain};
pub use data::DataError;
pub use default_cc::{CcFunction, CcPart, CcReset, CcValue, DefaultCcLevel, SuggestedCc};
pub use drawbar::{
    Drawbar, DrawbarSetting, ORGAN_HIGHEST_NOTE, ORGAN_LOWEST_NOTE, ORGAN_REFERENCE_NOTE,
    OrganFeatures, OrganLevel, OrganOption, OrganValue, VibratoChorus,
};
pub use drum_map::{
    DrumControl, DrumFeatures, DrumInstrument, DrumNoteMapLevel, MutuallyExclusiveSet,
};
pub use gm2::{Gm2FunctionBlock, Gm2Role, Gm2SingleChannel};
pub use mpe::{
    ChannelResponse, ControllerSupport, MpeChannels, MpeExpression, MpeFeatures, MpeOverlapError,
    MpeZoneSet, MpeZoneSpan, MpeZoneSpanError, PitchBendSupport, ProfileZone, ProfileZones,
    ProfileZonesError,
};
pub use mpe_rule::{EnabledMpeZones, MpeProfileRule, mpe_zones};
pub use profile::{ProfileLevel, ProfileSpec};
pub use profile_details::{ProfileDetails, ProfileDetailsError};
pub use rotary::{RotaryControl, RotarySpeaker, RotaryValue};
pub use two_state::{SwitchMeaning, TwoState};
