//! The Drawbar Organ Profile: the controls of an electric organ.
//!
//! A drawbar organ mixes its tone from nine sliders, the *drawbars*, each adding one pitch. While
//! this Profile is on for a Channel, nine *Registered Controllers* set the drawbars (M2-121 section
//! 5.1.2, Tables 6 and 7). A few optional ones set its vibrato/chorus, percussion and key click
//! (section 6.1.2, Table 10).
//!
//! [`Drawbar`] is the nine, [`Setting`] the nine positions of a drawbar and the 32-bit range each
//! covers, [`OptionalParameter`] the optional controllers, and [`Features`] a device's answer about
//! which it has (section 4.2). This crate only describes the controls; your program connects them
//! to its own sound. [`Level::enabled_level_on`] says whether another device has the Profile on.

use core::ops::RangeInclusive;
use tutti_units::{Db, Unit};

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;
use tutti_midi1::channel_mode::Mode;
use tutti_midi1::{control_change::ControllerNumber, parameter_number::Rpn};
use tutti_ump::midi2::ControlValue;

use crate::channel_mode::{self, common_response};
use crate::common::Levels;
use crate::common::standard;
use crate::data::Bitmap;
use crate::profile_details::DataError;
use crate::two_state::{SwitchMeaning, TwoState};
use tutti_midi_ci::profile_configuration::details::InquiryTarget;
use tutti_midi_ci::profile_configuration::id;

/// Returns the gain that a volume controller value sets, `40 * log10(value / 0xFFFFFFFF)` dB
/// (M2-121 §5.1.3, Table 8 and Table 9): 0 dB at the maximum value and silence (`-inf` dB) at
/// 0. It applies to Control Change 7 and 11. The Default Drum Note Map has the same curve in
/// [`drum_note_map::volume_gain`](crate::drum_note_map::volume_gain).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::drawbar_organ::volume_gain;
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::Db;
///
/// assert_eq!(volume_gain(ControlValue::MAX), Db::new(0.0));
/// ```
#[must_use]
pub fn volume_gain(value: ControlValue) -> Db {
    crate::curve::volume_gain(value)
}

/// How completely a device implements the Drawbar Organ Profile (M2-121 §4.1, Table 4, the
/// Profile Level byte).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
/// # use tutti_midi_ci::header::Header;
/// # use tutti_midi_ci::profile_configuration::initiator::Initiator;
/// # use tutti_midi_ci::profile_configuration::initiator::Table;
/// # use tutti_midi_ci::message::Decoded;
/// # use tutti_midi_ci::Muid;
/// # use tutti_midi_ci::profile_configuration::id::Id;
/// # use tutti_midi_ci::message::Message;
/// # use tutti_midi_ci::profile_configuration::NumberOfChannels;
/// # use tutti_midi_ci::profile_configuration::EnabledReport;
/// # use tutti_midi_ci::profile_configuration::Message as ConfigurationMessage;
/// # use tutti_ump::Instant;
/// # // The table an Initiator keeps after the peer reports `profile` enabled at `address`.
/// # fn profile_table(address: tutti_midi_ci::header::DeviceId, profile: Id, _enabled: bool) -> Table {
/// #     let (own, peer) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
/// #     let now = Instant::from_micros(0);
/// #     let mut initiator = Initiator::new(own, peer, std::time::Duration::from_secs(1), now, &mut Vec::new());
/// #     let mut header = Header::new(peer);
/// #     header.device_id = address;
/// #     let report = EnabledReport { header, profile, channels: Some(NumberOfChannels::new(1).unwrap()) };
/// #     let message = Message::ProfileConfiguration(ConfigurationMessage::EnabledReport(report));
/// #     initiator.on_message(&Decoded::Message(message), now, &mut Vec::new());
/// #     initiator.table().clone()
/// # }
/// use tutti_midi_ci_profiles::common::Levels;
/// use tutti_midi_ci_profiles::drawbar_organ::Level;
/// use tutti_midi1::MidiChannel;
///
/// let channel = MidiChannel::new(0).unwrap();
/// let table = profile_table(DeviceId::Channel(channel), Level::ExtendedFeatureSet.profile_id(), true);
/// assert_eq!(Level::enabled_level_on(&table, channel), Some(Level::ExtendedFeatureSet));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// Level `0x00`: some implementation, not to the minimum requirements.
    Partial,
    /// Level `0x01`: meets the minimum requirements.
    MeetsMinimumRequirements,
    /// Level `0x02`: implements some extended or optional features.
    ExtendedFeatureSet,
}

impl Levels for Level {
    const LEVELS: &'static [Self] = &[
        Self::ExtendedFeatureSet,
        Self::MeetsMinimumRequirements,
        Self::Partial,
    ];
    const HIGHEST_POSSIBLE: Option<Self> = Some(Self::ExtendedFeatureSet);

    /// The Profile Id of the Profile at this level (M2-121 Table 4): Bank
    /// `0x20`, Number `0x01`, Version `0x01`. The Profile works on a Channel (M2-121 §4), so
    /// only a channel address counts.
    fn profile_id(self) -> id::Id {
        let level = match self {
            Self::Partial => 0x00,
            Self::MeetsMinimumRequirements => 0x01,
            Self::ExtendedFeatureSet => 0x02,
        };
        standard(PROFILE_BANK, PROFILE_NUMBER, U7::masked(level))
    }
}

impl Level {
    /// The mode every Channel of the Profile runs in: Mode 3, Omni Off, Poly (M2-121 §5.1.4).
    pub const MODE: Mode = Mode::OmniOffPoly;

    /// Whether the organ responds to the velocity of a Note On and a Note Off, given the user's
    /// setting if there is one: it does not by default, and a user setting overrides that
    /// (M2-121 §5.1.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::Level;
    ///
    /// assert!(!Level::responds_to_velocity(None));
    /// assert!(Level::responds_to_velocity(Some(true)));
    /// ```
    #[must_use]
    pub const fn responds_to_velocity(user_setting: Option<bool>) -> bool {
        match user_setting {
            Some(setting) => setting,
            None => false,
        }
    }

    /// Whether the organ responds to Poly Pressure when the user has set nothing (M2-121 §6.1.3).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::Level;
    ///
    /// let user_setting: Option<bool> = None;
    /// assert!(!user_setting.unwrap_or(Level::POLY_PRESSURE_BY_DEFAULT));
    /// ```
    pub const POLY_PRESSURE_BY_DEFAULT: bool = false;

    /// Whether the organ responds to Channel Pressure when the user has set nothing (M2-121
    /// §6.1.4).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::Level;
    ///
    /// let user_setting = Some(true);
    /// assert!(user_setting.unwrap_or(Level::CHANNEL_PRESSURE_BY_DEFAULT));
    /// ```
    pub const CHANNEL_PRESSURE_BY_DEFAULT: bool = false;

    /// Hold 1 (Damper/Sustain), Control Change 64: an optional Control Change whose
    /// value is a [`TwoState`] (M2-121 §6.1.1.1).
    pub const HOLD_1: ControllerNumber = ControllerNumber::DAMPER_PEDAL;

    /// The value Hold 1 has by default: `0x00000000`, off (M2-121 §6.1.1.1).
    pub const HOLD_1_DEFAULT: ControlValue = ControlValue::MIN;

    /// Returns `true` if a Hold 1 (sustain pedal) value keeps the notes sounding.
    ///
    /// `0x80000000` to `0xFFFFFFFF` is on, and `0x00000000` to `0x7FFFFFFF` off (M2-121 section
    /// 6.1.1.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::Level;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert!(Level::hold_1_is_on(ControlValue::CENTER));
    /// assert!(!Level::hold_1_is_on(Level::HOLD_1_DEFAULT));
    /// ```
    #[must_use]
    pub fn hold_1_is_on(value: ControlValue) -> bool {
        TwoState::from(value) == TwoState::High
    }

    /// The gain Volume (Control Change 7) and Expression (Control Change 11) give together: each
    /// sets its own gain along the curve of [`volume_gain`] and the resulting volume depends on
    /// both, so the gains add in dB (M2-121 §5.1.3.1 and §5.1.3.2).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::Level;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_units::Db;
    ///
    /// assert_eq!(Level::channel_gain(ControlValue::MAX, ControlValue::MAX), Db::new(0.0));
    /// ```
    #[must_use]
    pub fn channel_gain(volume: ControlValue, expression: ControlValue) -> Db {
        Db::new(volume_gain(volume).get() + volume_gain(expression).get())
    }

    /// What a receiver does on a Mode message (M2-121 §5.1.4.1 to §5.1.4.7): All Sound Off mutes
    /// at once, Reset All Controllers resets as
    /// [`channel_mode::ResetAllControllers`] says, All Notes Off, Omni Mode Off,
    /// Omni Mode On and Mono Mode On turn the notes off and leave the mode, and Poly Mode On turns
    /// the notes off and sets [`MODE`](Self::MODE).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::channel_mode::{Effect, Message, Response};
    /// use tutti_midi_ci_profiles::drawbar_organ::Level;
    ///
    /// assert_eq!(
    ///     Level::mode_response(Message::PolyModeOn),
    ///     Response::Effect(Effect::TurnOffNotesAndSetMode(Level::MODE))
    /// );
    /// ```
    #[must_use]
    pub const fn mode_response(message: channel_mode::Message) -> channel_mode::Response {
        match common_response(message) {
            Some(response) => response,
            None => match message {
                channel_mode::Message::PolyModeOn => channel_mode::Response::Effect(
                    channel_mode::Effect::TurnOffNotesAndSetMode(Self::MODE),
                ),
                _ => channel_mode::Response::Effect(channel_mode::Effect::TurnOffNotes),
            },
        }
    }
}

/// The Profile Number Bank (M2-121 Table 4).
const PROFILE_BANK: U7 = U7::new(0x20).unwrap();
/// The Profile Number.
const PROFILE_NUMBER: U7 = U7::new(0x01).unwrap();

/// The lowest Note Number the organ sounds (M2-121 §5.1.1): 36.
pub const LOWEST_NOTE_NUMBER: U7 = U7::new(36).unwrap();
/// The highest Note Number the organ sounds (M2-121 §5.1.1): 96.
pub const HIGHEST_NOTE_NUMBER: U7 = U7::new(96).unwrap();
/// The Note Number that sounds A=440 Hz on the 8' drawbar by default (M2-121
/// §5.1.1): 69.
pub const A440_NOTE_NUMBER: U7 = U7::new(69).unwrap();

/// One of the nine drawbars of a voice, named for its organ pipe length in feet.
///
/// A shorter length is a higher pitch (M2-121 sections 3.1 and 5.1.2, Table 7).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::drawbar_organ::Drawbar;
///
/// assert_eq!(Drawbar::Feet8.controller().index().get(), 0x32);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, WireEnum)]
pub enum Drawbar {
    /// The 16' drawbar (Registered Controller `0x40 0x30`).
    #[wire(0x30)]
    Feet16,
    /// The 5-1/3' drawbar (Registered Controller `0x40 0x31`).
    #[wire(0x31)]
    Feet5And1Third,
    /// The 8' drawbar (Registered Controller `0x40 0x32`).
    #[wire(0x32)]
    Feet8,
    /// The 4' drawbar (Registered Controller `0x40 0x33`).
    #[wire(0x33)]
    Feet4,
    /// The 2-2/3' drawbar (Registered Controller `0x40 0x34`).
    #[wire(0x34)]
    Feet2And2Thirds,
    /// The 2' drawbar (Registered Controller `0x40 0x35`).
    #[wire(0x35)]
    Feet2,
    /// The 1-3/5' drawbar (Registered Controller `0x40 0x36`).
    #[wire(0x36)]
    Feet1And3Fifths,
    /// The 1-1/3' drawbar (Registered Controller `0x40 0x37`).
    #[wire(0x37)]
    Feet1And1Third,
    /// The 1' drawbar (Registered Controller `0x40 0x38`).
    #[wire(0x38)]
    Feet1,
}

/// The bank of every Registered Controller of the Profile (M2-121 Table 7,
/// Table 10).
const BANK: U7 = U7::new(0x40).unwrap();

impl Drawbar {
    /// Returns the Registered Controller that sets the drawbar (Table 7).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::Drawbar;
    ///
    /// let controller = Drawbar::Feet8.controller();
    /// assert_eq!(Drawbar::from_controller(controller), Some(Drawbar::Feet8));
    /// assert_eq!(controller.index().get(), 0x32);
    /// ```
    #[must_use]
    pub const fn controller(self) -> Rpn {
        Rpn::new(BANK, U7::masked(self.get()))
    }

    /// Returns the drawbar that a Registered Controller sets, or `None` if it sets none.
    ///
    /// # Examples
    ///
    /// The example on [`controller`](Self::controller) shows both directions.
    #[must_use]
    pub fn from_controller(controller: Rpn) -> Option<Self> {
        (controller.bank() == BANK)
            .then(|| Self::new(controller.index().get()))
            .flatten()
    }
}

/// How far a drawbar is pulled out, from 0 (off) to 8 (full).
///
/// The positions are those of M2-121 section 5.1.2, Table 6.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::drawbar_organ::Setting;
///
/// assert_eq!(Setting::new(8), Some(Setting::FULL));
/// assert_eq!(Setting::new(9), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a drawbar setting (0 to 8)", valid = |raw| raw <= 8))]
pub struct Setting(u8);

/// Table 6: the first value each setting covers and its discrete value.
const SETTINGS: [(ControlValue, ControlValue); 9] = [
    (
        ControlValue::new(0x0000_0000),
        ControlValue::new(0x0E38_E38E),
    ),
    (
        ControlValue::new(0x1C71_C71C),
        ControlValue::new(0x2AAA_AAAB),
    ),
    (
        ControlValue::new(0x38E3_8E38),
        ControlValue::new(0x471C_71C7),
    ),
    (
        ControlValue::new(0x5555_5555),
        ControlValue::new(0x638E_38E4),
    ),
    (
        ControlValue::new(0x71C7_1C71),
        ControlValue::new(0x8000_0000),
    ),
    (
        ControlValue::new(0x8E38_E38D),
        ControlValue::new(0x9C71_C71D),
    ),
    (
        ControlValue::new(0xAAAA_AAAA),
        ControlValue::new(0xB8E3_8E39),
    ),
    (
        ControlValue::new(0xC71C_71C6),
        ControlValue::new(0xD555_5556),
    ),
    (
        ControlValue::new(0xE38E_38E2),
        ControlValue::new(0xF1C7_1C72),
    ),
];

/// The setting a received value falls in. A receiver supports the full
/// range (§5.1.2): every value is in one of the nine.
impl From<ControlValue> for Setting {
    fn from(value: ControlValue) -> Self {
        // The first row starts at 0, so at least one row starts at or below
        // any value, and at most nine do: the setting is `0..=8`.
        let started = SETTINGS.partition_point(|&(first, _)| first <= value);
        match u8::try_from(started - 1).ok().and_then(Self::new) {
            Some(setting) => setting,
            None => unreachable!("the nine rows of Table 6 cover every value"),
        }
    }
}

impl Setting {
    /// Off or In.
    pub const OFF: Self = Self::new(0).unwrap();
    /// Full or Out.
    pub const FULL: Self = Self::new(8).unwrap();

    /// Returns the range of 32-bit controller values that select this position.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::Setting;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert_eq!(*Setting::OFF.range().start(), ControlValue::MIN);
    /// assert_eq!(*Setting::FULL.range().end(), ControlValue::MAX);
    /// ```
    #[must_use]
    pub fn range(self) -> RangeInclusive<ControlValue> {
        let first = SETTINGS[usize::from(self.get())].0;
        let last = SETTINGS
            .get(usize::from(self.get()) + 1)
            .map_or(u32::MAX, |&(next, _)| next.get() - 1);
        first..=ControlValue::new(last)
    }

    /// Returns the 32-bit value that a sender uses to select this position.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::Setting;
    ///
    /// assert_eq!(Setting::from(Setting::FULL.discrete_value()), Setting::FULL);
    /// ```
    #[must_use]
    pub fn discrete_value(self) -> ControlValue {
        SETTINGS[usize::from(self.get())].1
    }
}

/// The names of the six vibrato/chorus types (M2-121 §6.1.2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VibratoChorusType {
    /// Vibrato 1.
    V1,
    /// Chorus 1.
    C1,
    /// Vibrato 2.
    V2,
    /// Chorus 2.
    C2,
    /// Vibrato 3.
    V3,
    /// Chorus 3.
    C3,
}

/// §6.1.2.1: the first value each type covers.
const VIBRATO_CHORUS: [(ControlValue, VibratoChorusType); 6] = [
    (ControlValue::new(0x0000_0000), VibratoChorusType::V1),
    (ControlValue::new(0x2AAA_AAAA), VibratoChorusType::C1),
    (ControlValue::new(0x5555_5555), VibratoChorusType::V2),
    (ControlValue::new(0x8000_0000), VibratoChorusType::C2),
    (ControlValue::new(0xAAAA_AAAA), VibratoChorusType::V3),
    (ControlValue::new(0xD555_5555), VibratoChorusType::C3),
];

/// The type a received value falls in.
impl From<ControlValue> for VibratoChorusType {
    fn from(value: ControlValue) -> Self {
        // The first row starts at 0, so at least one row starts at or below
        // any value and `at` is at least 1.
        let at = VIBRATO_CHORUS.partition_point(|&(first, _)| first <= value);
        VIBRATO_CHORUS[at - 1].1
    }
}

impl VibratoChorusType {
    /// The values the type covers.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::VibratoChorusType;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert_eq!(*VibratoChorusType::V1.range().start(), ControlValue::MIN);
    /// assert_eq!(*VibratoChorusType::C3.range().end(), ControlValue::MAX);
    /// ```
    #[must_use]
    pub fn range(self) -> RangeInclusive<ControlValue> {
        // The rows are in the order of the variants.
        let at = self as usize;
        let last = VIBRATO_CHORUS
            .get(at + 1)
            .map_or(u32::MAX, |&(next, _)| next.get() - 1);
        VIBRATO_CHORUS[at].0..=ControlValue::new(last)
    }
}

/// How the value of an optional controller of the Drawbar Organ Profile is read (M2-121 §6.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueRange {
    /// One of the six [`VibratoChorusType`] types.
    VibratoChorusType,
    /// A [`TwoState`] of this meaning.
    Switch(SwitchMeaning),
    /// `0x00000000` to `0xFFFFFFFF`, none to full.
    Amount,
}

/// An optional Registered Controller of the Profile (M2-121 §6.1.2, Table 10).
/// Registered Controller `0x40 0x3F` is reserved and has no variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, WireEnum)]
pub enum OptionalParameter {
    /// Vibrato / Chorus Type (Registered Controller `0x40 0x39`).
    #[wire(0x39)]
    VibratoChorusType,
    /// Vibrato / Chorus Off / On (Registered Controller `0x40 0x3A`).
    #[wire(0x3a)]
    VibratoChorusOffOn,
    /// Percussion Off / On (Registered Controller `0x40 0x3B`).
    #[wire(0x3b)]
    PercussionOffOn,
    /// Percussion Normal / Soft (Registered Controller `0x40 0x3C`).
    #[wire(0x3c)]
    PercussionNormalSoft,
    /// Percussion Slow / Fast (Registered Controller `0x40 0x3D`).
    #[wire(0x3d)]
    PercussionSlowFast,
    /// Percussion 2nd / 3rd Harmonic (Registered Controller `0x40 0x3E`).
    #[wire(0x3e)]
    PercussionType,
    /// Amount of Key Click (Registered Controller `0x40 0x40`).
    #[wire(0x40)]
    AmountOfKeyClick,
    /// Amount of Crosstalk / Leakage (Registered Controller `0x40 0x41`).
    #[wire(0x41)]
    AmountOfCrosstalkLeakage,
}

impl OptionalParameter {
    /// The Registered Controller (Table 10).
    ///
    /// # Examples
    ///
    /// See the example on [`from_controller`](Self::from_controller).
    #[must_use]
    pub const fn controller(self) -> Rpn {
        Rpn::new(BANK, U7::masked(self.get()))
    }

    /// Returns the optional control that a Registered Controller sets, or `None` if it sets none.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::OptionalParameter;
    ///
    /// let controller = OptionalParameter::PercussionOffOn.controller();
    /// assert_eq!(controller.index().get(), 0x3B);
    /// assert_eq!(
    ///     OptionalParameter::from_controller(controller),
    ///     Some(OptionalParameter::PercussionOffOn)
    /// );
    /// ```
    #[must_use]
    pub fn from_controller(controller: Rpn) -> Option<Self> {
        (controller.bank() == BANK)
            .then(|| Self::new(controller.index().get()))
            .flatten()
    }

    /// How its value is read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::{OptionalParameter, ValueRange};
    /// use tutti_midi_ci_profiles::two_state::SwitchMeaning;
    ///
    /// assert_eq!(
    ///     OptionalParameter::PercussionType.value_kind(),
    ///     ValueRange::Switch(SwitchMeaning::SecondThirdHarmonic)
    /// );
    /// ```
    #[must_use]
    pub const fn value_kind(self) -> ValueRange {
        match self {
            Self::VibratoChorusType => ValueRange::VibratoChorusType,
            Self::AmountOfKeyClick | Self::AmountOfCrosstalkLeakage => ValueRange::Amount,
            Self::VibratoChorusOffOn | Self::PercussionOffOn => {
                ValueRange::Switch(SwitchMeaning::OffOn)
            }
            Self::PercussionNormalSoft => ValueRange::Switch(SwitchMeaning::NormalSoft),
            Self::PercussionSlowFast => ValueRange::Switch(SwitchMeaning::SlowFast),
            Self::PercussionType => ValueRange::Switch(SwitchMeaning::SecondThirdHarmonic),
        }
    }

    /// The default value, for the options that state one: Vibrato/Chorus
    /// Off, and `0x80000000` for the two amounts.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::OptionalParameter;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let amount = OptionalParameter::AmountOfKeyClick.default_value();
    /// assert_eq!(amount, Some(ControlValue::CENTER));
    /// assert_eq!(OptionalParameter::PercussionType.default_value(), None);
    /// ```
    #[must_use]
    pub const fn default_value(self) -> Option<ControlValue> {
        match self {
            Self::VibratoChorusOffOn => Some(ControlValue::new(0)),
            Self::AmountOfKeyClick | Self::AmountOfCrosstalkLeakage => Some(ControlValue::CENTER),
            _ => None,
        }
    }
}

/// Which optional features of the organ Profile a device has.
///
/// It is the one byte of data that a device sends when asked about the Optional Features target
/// (M2-121 section 4.2, Table 5).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::drawbar_organ::Features;
///
/// let features = Features { percussion: true, ..Features::default() };
/// assert_eq!(Features::from_data(&features.to_data()), Ok(features));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Features {
    /// Whether the receiver supports Soft Pedal (Control Change 67), the Volume Normal/Soft
    /// tab, bit `D0`.
    pub soft_pedal: bool,
    /// Whether the receiver supports both vibrato/chorus controllers, bit `D1`.
    pub vibrato_chorus: bool,
    /// Whether the receiver supports all four percussion controllers, bit `D2`.
    pub percussion: bool,
    /// Whether the receiver supports Amount of Key Click, bit `D3`.
    pub amount_of_key_click: bool,
    /// Whether the receiver supports Amount of Crosstalk/Leakage, bit `D4`.
    pub amount_of_crosstalk_leakage: bool,
}

impl Features {
    /// The Inquiry Target of the Optional Features Details message (§4.2.1).
    pub const INQUIRY_TARGET: InquiryTarget = InquiryTarget::new(U7::new(0x01).unwrap());

    /// `D0` to `D4`; `D5` to `D7` are reserved.
    const DEFINED: u64 = 0b1_1111;

    /// The Target Data length: one bitmap byte.
    pub const DATA_LEN: usize = 1;

    /// Returns the Inquiry Target Data. The reserved bits `D5` to `D7` are zero.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drawbar_organ::Features;
    ///
    /// let features = Features { soft_pedal: true, amount_of_key_click: true, ..Features::default() };
    /// assert_eq!(features.to_data(), [0b0_1001]);
    /// assert_eq!(Features::from_data(&features.to_data()), Ok(features));
    /// ```
    #[must_use]
    pub fn to_data(self) -> [u8; Self::DATA_LEN] {
        Bitmap::from([
            self.soft_pedal,
            self.vibrato_chorus,
            self.percussion,
            self.amount_of_key_click,
            self.amount_of_crosstalk_leakage,
        ])
        .to_bytes()
    }

    /// Reads the Inquiry Target Data.
    ///
    /// # Errors
    ///
    /// [`DataError`] for anything but one byte with the reserved bits clear.
    ///
    /// # Examples
    ///
    /// See the example on [`to_data`](Self::to_data).
    pub fn from_data(data: &[u8]) -> Result<Self, DataError> {
        let bitmap = Bitmap::read::<1>(data, Self::DEFINED)?;
        Ok(Self {
            soft_pedal: bitmap.is_set(0),
            vibrato_chorus: bitmap.is_set(1),
            percussion: bitmap.is_set(2),
            amount_of_key_click: bitmap.is_set(3),
            amount_of_crosstalk_leakage: bitmap.is_set(4),
        })
    }
}

#[cfg(test)]
mod tests;
