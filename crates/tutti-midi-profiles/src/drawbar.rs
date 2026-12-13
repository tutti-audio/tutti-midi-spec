//! The Drawbar Organ Profile (M2-121) as typed controls.
//!
//! While the Profile is enabled on a channel, nine Registered Controllers set
//! the organ's drawbars (§5.1.2, Table 6 and Table 7) and a few optional ones
//! its vibrato/chorus, percussion and key click (§6.1.2, Table 10).
//! [`Drawbar`] is the nine, [`DrawbarSetting`] the nine positions a drawbar
//! has and the 32-bit range each covers, [`OrganOption`] the optional
//! controllers, and [`OrganFeatures`] the Reply to a Profile Details Inquiry
//! (§4.2). The data routes nothing; an application binds it.
//! [`OrganLevel::enabled_on`] says whether a peer has the Profile enabled on a
//! channel.

use core::ops::RangeInclusive;
use tutti_units::{Db, Unit};

use tutti_midi_derive::WireEnum;
use tutti_ump::{ControlValue, ControllerNumber, Rpn, U7};

use super::SwitchMeaning;
use crate::data::Bitmap;
use crate::mode::{ModeEffect, ModeMessage, ModeResponse, common_response};
use crate::profile::standard;
use crate::{ChannelMode, DataError, ProfileLevel, TwoState, volume_gain};
use tutti_midi_ci::{InquiryTarget, ProfileId};

/// How completely a device implements the Profile (M2-121 §4.1, Table 4, the
/// Profile Level byte).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OrganLevel {
    /// Level `0x00`: some implementation, not to the minimum requirements.
    Partial,
    /// Level `0x01`: meets the minimum requirements.
    MeetsMinimum,
    /// Level `0x02`: implements some extended or optional features.
    Extended,
}

impl ProfileLevel for OrganLevel {
    const LEVELS: &'static [Self] = &[Self::Extended, Self::MeetsMinimum, Self::Partial];

    /// The Profile Id of the Profile at this level (M2-121 Table 4): Bank
    /// `0x20`, Number `0x01`, Version `0x01`. The Profile works on a Channel (M2-121 §4), so
    /// only a channel address counts.
    fn profile(self) -> ProfileId {
        let level = match self {
            Self::Partial => 0x00,
            Self::MeetsMinimum => 0x01,
            Self::Extended => 0x02,
        };
        standard(PROFILE_BANK, PROFILE_NUMBER, U7::masked(level))
    }
}

impl OrganLevel {
    /// The mode every Channel of the Profile runs in: Mode 3, Omni Off, Poly (M2-121 §5.1.4).
    pub const MODE: ChannelMode = ChannelMode::OmniOffPoly;

    /// Whether the organ responds to the velocity of a Note On and a Note Off, given the user's
    /// setting if there is one: it does not by default, and a user setting overrides that
    /// (M2-121 §5.1.1).
    #[must_use]
    pub const fn responds_to_velocity(user_setting: Option<bool>) -> bool {
        match user_setting {
            Some(setting) => setting,
            None => false,
        }
    }

    /// Hold 1 (Damper/Sustain), CC#64: an optional Control Change whose
    /// value is a [`TwoState`] (M2-121 §6.1.1.1).
    pub const HOLD_1: ControllerNumber = ControllerNumber::SUSTAIN;

    /// The value Hold 1 has by default: `0x00000000`, off (M2-121 §6.1.1.1).
    pub const HOLD_1_DEFAULT: ControlValue = ControlValue::MIN;

    /// Whether a Hold 1 value holds the notes: `0x80000000` to `0xFFFFFFFF` is on, and
    /// `0x00000000` to `0x7FFFFFFF` off (M2-121 §6.1.1.1).
    #[must_use]
    pub fn holds(value: ControlValue) -> bool {
        TwoState::from(value) == TwoState::High
    }

    /// The gain Volume (CC#7) and Expression (CC#11) give together: each sets its own gain along
    /// the curve of [`volume_gain`] and the resulting volume depends on both, so the gains add in
    /// dB (M2-121 §5.1.3.1 and §5.1.3.2).
    #[must_use]
    pub fn channel_gain(volume: ControlValue, expression: ControlValue) -> Db {
        Db::new(volume_gain(volume).get() + volume_gain(expression).get())
    }

    /// What a receiver does on a Mode message (M2-121 §5.1.4.1 to §5.1.4.7): All Sound Off mutes
    /// at once, Reset All Controllers resets as
    /// [`ProfileReset`](crate::ProfileReset) says, All Notes Off, Omni Mode Off,
    /// Omni Mode On and Mono Mode On turn the notes off and leave the mode, and Poly Mode On turns
    /// the notes off and sets [`MODE`](Self::MODE).
    #[must_use]
    pub const fn mode_response(message: ModeMessage) -> ModeResponse {
        match common_response(message) {
            Some(response) => response,
            None => match message {
                ModeMessage::PolyModeOn => {
                    ModeResponse::Defined(ModeEffect::TurnOffNotesAndSetMode(Self::MODE))
                }
                _ => ModeResponse::Defined(ModeEffect::TurnOffNotes),
            },
        }
    }
}

/// The Profile Number Bank (M2-121 Table 4).
const PROFILE_BANK: U7 = U7::new(0x20).unwrap();
/// The Profile Number.
const PROFILE_NUMBER: U7 = U7::new(0x01).unwrap();

/// The lowest Note Number the organ sounds (M2-121 §5.1.1): 36.
pub const ORGAN_LOWEST_NOTE: U7 = U7::new(36).unwrap();
/// The highest Note Number the organ sounds (M2-121 §5.1.1): 96.
pub const ORGAN_HIGHEST_NOTE: U7 = U7::new(96).unwrap();
/// The Note Number that sounds A=440 Hz on the 8' drawbar by default (M2-121
/// §5.1.1): 69.
pub const ORGAN_REFERENCE_NOTE: U7 = U7::new(69).unwrap();

/// One of the nine drawbars of a voice (M2-121 §3.1, §5.1.2, Table 7), named
/// for its footage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, WireEnum)]
pub enum Drawbar {
    /// 16', RC `0x40 0x30`.
    #[wire(0x30)]
    Feet16,
    /// 5-1/3', RC `0x40 0x31`.
    #[wire(0x31)]
    Feet5And1Third,
    /// 8', RC `0x40 0x32`.
    #[wire(0x32)]
    Feet8,
    /// 4', RC `0x40 0x33`.
    #[wire(0x33)]
    Feet4,
    /// 2-2/3', RC `0x40 0x34`.
    #[wire(0x34)]
    Feet2And2Thirds,
    /// 2', RC `0x40 0x35`.
    #[wire(0x35)]
    Feet2,
    /// 1-3/5', RC `0x40 0x36`.
    #[wire(0x36)]
    Feet1And3Fifths,
    /// 1-1/3', RC `0x40 0x37`.
    #[wire(0x37)]
    Feet1And1Third,
    /// 1', RC `0x40 0x38`.
    #[wire(0x38)]
    Feet1,
}

/// The bank of every Registered Controller of the Profile (M2-121 Table 7,
/// Table 10).
const BANK: U7 = U7::new(0x40).unwrap();

impl Drawbar {
    /// The Registered Controller that sets the drawbar (Table 7).
    #[must_use]
    pub const fn controller(self) -> Rpn {
        Rpn::new(BANK, U7::masked(self.get()))
    }

    /// The drawbar a Registered Controller sets, or `None`.
    #[must_use]
    pub fn of_controller(controller: Rpn) -> Option<Self> {
        (controller.bank() == BANK)
            .then(|| Self::new(controller.index().get()))
            .flatten()
    }
}

/// A drawbar position, `0..=8`: 0 is Off or In, 8 is Full or Out (M2-121
/// §5.1.2, Table 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a drawbar setting (0 to 8)", valid = |raw| raw <= 8))]
pub struct DrawbarSetting(u8);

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
impl From<ControlValue> for DrawbarSetting {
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

impl DrawbarSetting {
    /// Off or In.
    pub const OFF: Self = Self::new(0).unwrap();
    /// Full or Out.
    pub const FULL: Self = Self::new(8).unwrap();

    /// The values the setting covers.
    #[must_use]
    pub fn range(self) -> RangeInclusive<ControlValue> {
        let first = SETTINGS[usize::from(self.get())].0;
        let last = SETTINGS
            .get(usize::from(self.get()) + 1)
            .map_or(u32::MAX, |&(next, _)| next.get() - 1);
        first..=ControlValue::new(last)
    }

    /// The value a sender gives the setting when it switches to it.
    #[must_use]
    pub fn discrete_value(self) -> ControlValue {
        SETTINGS[usize::from(self.get())].1
    }
}

/// The names of the six vibrato/chorus types (M2-121 §6.1.2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VibratoChorus {
    /// V1.
    V1,
    /// C1.
    C1,
    /// V2.
    V2,
    /// C2.
    C2,
    /// V3.
    V3,
    /// C3.
    C3,
}

/// §6.1.2.1: the first value each type covers.
const VIBRATO_CHORUS: [(ControlValue, VibratoChorus); 6] = [
    (ControlValue::new(0x0000_0000), VibratoChorus::V1),
    (ControlValue::new(0x2AAA_AAAA), VibratoChorus::C1),
    (ControlValue::new(0x5555_5555), VibratoChorus::V2),
    (ControlValue::new(0x8000_0000), VibratoChorus::C2),
    (ControlValue::new(0xAAAA_AAAA), VibratoChorus::V3),
    (ControlValue::new(0xD555_5555), VibratoChorus::C3),
];

/// The type a received value falls in.
impl From<ControlValue> for VibratoChorus {
    fn from(value: ControlValue) -> Self {
        // The first row starts at 0, so at least one row starts at or below
        // any value and `at` is at least 1.
        let at = VIBRATO_CHORUS.partition_point(|&(first, _)| first <= value);
        VIBRATO_CHORUS[at - 1].1
    }
}

impl VibratoChorus {
    /// The values the type covers.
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

/// How an optional controller's value is read (M2-121 §6.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OrganValue {
    /// One of the six [`VibratoChorus`] types.
    VibratoChorus,
    /// A [`TwoState`], meaning [`OrganOption::switch_meaning`].
    Switch,
    /// `0x00000000` to `0xFFFFFFFF`, none to full.
    Amount,
}

/// An optional Registered Controller of the Profile (M2-121 §6.1.2, Table 10).
/// RC `0x40 0x3F` is reserved and has no variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, WireEnum)]
pub enum OrganOption {
    /// Vibrato / Chorus Type, RC `0x40 0x39`.
    #[wire(0x39)]
    VibratoChorusType,
    /// Vibrato / Chorus Off / On, RC `0x40 0x3A`.
    #[wire(0x3a)]
    VibratoChorusOn,
    /// Percussion Off / On, RC `0x40 0x3B`.
    #[wire(0x3b)]
    PercussionOn,
    /// Percussion Normal / Soft, RC `0x40 0x3C`.
    #[wire(0x3c)]
    PercussionSoft,
    /// Percussion Slow / Fast, RC `0x40 0x3D`.
    #[wire(0x3d)]
    PercussionFast,
    /// Percussion 2nd / 3rd Harmonic, RC `0x40 0x3E`.
    #[wire(0x3e)]
    PercussionThird,
    /// Amount of Key Click, RC `0x40 0x40`.
    #[wire(0x40)]
    KeyClick,
    /// Amount of Crosstalk / Leakage, RC `0x40 0x41`.
    #[wire(0x41)]
    Crosstalk,
}

impl OrganOption {
    /// The Registered Controller (Table 10).
    #[must_use]
    pub const fn controller(self) -> Rpn {
        Rpn::new(BANK, U7::masked(self.get()))
    }

    /// The option a Registered Controller sets, or `None`.
    #[must_use]
    pub fn of_controller(controller: Rpn) -> Option<Self> {
        (controller.bank() == BANK)
            .then(|| Self::new(controller.index().get()))
            .flatten()
    }

    /// How its value is read.
    #[must_use]
    pub const fn value_kind(self) -> OrganValue {
        match self {
            Self::VibratoChorusType => OrganValue::VibratoChorus,
            Self::KeyClick | Self::Crosstalk => OrganValue::Amount,
            _ => OrganValue::Switch,
        }
    }

    /// What the two states mean, for the switches (`None` for the others).
    #[must_use]
    pub const fn switch_meaning(self) -> Option<SwitchMeaning> {
        match self {
            Self::VibratoChorusOn | Self::PercussionOn => Some(SwitchMeaning::OffOn),
            Self::PercussionSoft => Some(SwitchMeaning::NormalSoft),
            Self::PercussionFast => Some(SwitchMeaning::SlowFast),
            Self::PercussionThird => Some(SwitchMeaning::SecondThirdHarmonic),
            Self::VibratoChorusType | Self::KeyClick | Self::Crosstalk => None,
        }
    }

    /// The default value, for the options that state one: Vibrato/Chorus
    /// Off, and `0x80000000` for the two amounts.
    #[must_use]
    pub const fn default_value(self) -> Option<ControlValue> {
        match self {
            Self::VibratoChorusOn => Some(ControlValue::new(0)),
            Self::KeyClick | Self::Crosstalk => Some(ControlValue::CENTER),
            _ => None,
        }
    }
}

/// The optional features a receiver declares in its Reply to a Profile
/// Details Inquiry for the Optional Features target (M2-121 §4.2, Table 5): the
/// one-byte Inquiry Target Data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OrganFeatures {
    /// Soft Pedal, CC#67, the Volume Normal/Soft tab (`D0`).
    pub soft_pedal: bool,
    /// Both vibrato/chorus controllers (`D1`).
    pub vibrato_chorus: bool,
    /// All four percussion controllers (`D2`).
    pub percussion: bool,
    /// Amount of Key Click (`D3`).
    pub key_click: bool,
    /// Amount of Crosstalk/Leakage (`D4`).
    pub crosstalk: bool,
}

impl OrganFeatures {
    /// The Inquiry Target of the Optional Features Details message (§4.2.1).
    pub const INQUIRY_TARGET: InquiryTarget = InquiryTarget::new(U7::new(0x01).unwrap());

    /// `D0` to `D4`; `D5` to `D7` are reserved.
    const DEFINED: u64 = 0b1_1111;

    /// The Target Data length: one bitmap byte.
    pub const DATA_LEN: usize = 1;

    /// The Inquiry Target Data. The reserved bits `D5` to `D7` are zero.
    #[must_use]
    pub fn to_data(self) -> [u8; Self::DATA_LEN] {
        Bitmap::of_flags([
            self.soft_pedal,
            self.vibrato_chorus,
            self.percussion,
            self.key_click,
            self.crosstalk,
        ])
        .to_bytes()
    }

    /// Reads the Inquiry Target Data.
    ///
    /// # Errors
    ///
    /// [`DataError`] for anything but one byte with the reserved bits clear.
    pub fn from_data(data: &[u8]) -> Result<Self, DataError> {
        let bitmap = Bitmap::read::<1>(data, Self::DEFINED)?;
        Ok(Self {
            soft_pedal: bitmap.flag(0),
            vibrato_chorus: bitmap.flag(1),
            percussion: bitmap.flag(2),
            key_click: bitmap.flag(3),
            crosstalk: bitmap.flag(4),
        })
    }
}

#[cfg(test)]
mod tests;
