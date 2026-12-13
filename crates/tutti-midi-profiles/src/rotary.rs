//! The Rotary Speaker Profile (M2-122) as typed controls.
//!
//! While the Profile is enabled on a channel, fourteen Registered Controllers
//! set the speaker (§3.2, Table 5 and Table 6); [`RotaryControl`] is the
//! table: the controller, how its value is read and its default. The data
//! routes nothing; an application binds it. [`RotarySpeaker::enabled_on`] says
//! whether a peer has the Profile enabled on a channel.

use tutti_midi_derive::WireEnum;
use tutti_ump::{ControlValue, Rpn, U7};

use super::SwitchMeaning;
use crate::ProfileSpec;
use crate::profile::level_one;
use tutti_midi_ci::ProfileId;

/// The Profile itself (M2-122 §3.1, Table 4): a single level, so a single
/// [`ProfileId`], [`RotarySpeaker::PROFILE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RotarySpeaker {}

/// The Profile Number Bank (M2-122 Table 4).
const PROFILE_BANK: U7 = U7::new(0x22).unwrap();
/// The Profile Number.
const PROFILE_NUMBER: U7 = U7::new(0x00).unwrap();

impl ProfileSpec for RotarySpeaker {
    /// The Profile Id (M2-122 §3.1, Table 4): bank `0x22`, number `0x00`, version
    /// `0x01`, level `0x01`. The Profile works on a Channel, so only a channel address counts.
    const PROFILE: ProfileId = level_one(PROFILE_BANK, PROFILE_NUMBER);
}

/// How a controller's value is read (M2-122 Table 5, Table 6, the Value Range
/// column).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RotaryValue {
    /// A two-state switch: [`TwoState`](super::TwoState), meaning
    /// [`RotaryControl::switch_meaning`].
    Switch,
    /// `0x00000000` to `0xFFFFFFFF`, slowest to fastest.
    Speed,
    /// `0x00000000` to `0xFFFFFFFF`, off to full.
    Level,
}

/// A Registered Controller of the Profile (M2-122 §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, WireEnum)]
pub enum RotaryControl {
    /// Rotary Speed, RC `0x60 0x20`: slow (chorale) or fast (tremolo). The one
    /// controller a Device shall respond to (§3.2.1); it may also read it as
    /// continuous.
    #[wire(0x20)]
    Speed,
    /// Rotary Effect, RC `0x60 0x21`: off or on.
    #[wire(0x21)]
    Effect,
    /// Rotary Brake, RC `0x60 0x22`: rotate or stop.
    #[wire(0x22)]
    Brake,
    /// Horn Slow Speed, RC `0x60 0x23`.
    #[wire(0x23)]
    HornSlowSpeed,
    /// Horn Fast Speed, RC `0x60 0x24`.
    #[wire(0x24)]
    HornFastSpeed,
    /// Woofer Slow Speed, RC `0x60 0x25`.
    #[wire(0x25)]
    WooferSlowSpeed,
    /// Woofer Fast Speed, RC `0x60 0x26`.
    #[wire(0x26)]
    WooferFastSpeed,
    /// Horn Accelerate Time, RC `0x60 0x27`.
    #[wire(0x27)]
    HornAccelerateTime,
    /// Horn Decelerate Time, RC `0x60 0x28`.
    #[wire(0x28)]
    HornDecelerateTime,
    /// Woofer Accelerate Time, RC `0x60 0x29`.
    #[wire(0x29)]
    WooferAccelerateTime,
    /// Woofer Decelerate Time, RC `0x60 0x2A`.
    #[wire(0x2a)]
    WooferDecelerateTime,
    /// Horn Level, RC `0x60 0x2B`.
    #[wire(0x2b)]
    HornLevel,
    /// Woofer Level, RC `0x60 0x2C`.
    #[wire(0x2c)]
    WooferLevel,
    /// Rotary Overdrive Amount, RC `0x60 0x2D`.
    #[wire(0x2d)]
    Overdrive,
}

impl RotarySpeaker {
    /// What a Reset All Controllers message sets (M2-122 §4.2.3.1, numbered 3.2.3.1 in the
    /// body of the specification): every control the Device supports, to its
    /// [`default_value`](RotaryControl::default_value). A Device resets the ones it supports.
    pub fn reset_all_controllers() -> impl Iterator<Item = (RotaryControl, ControlValue)> {
        RotaryControl::ALL
            .into_iter()
            .map(|control| (control, control.default_value()))
    }
}

/// The bank of every Registered Controller of the Profile.
const BANK: U7 = U7::new(0x60).unwrap();

impl RotaryControl {
    /// The Registered Controller.
    #[must_use]
    pub const fn controller(self) -> Rpn {
        Rpn::new(BANK, U7::masked(self.get()))
    }

    /// The control a Registered Controller sets, or `None`.
    #[must_use]
    pub fn of_controller(controller: Rpn) -> Option<Self> {
        (controller.bank() == BANK)
            .then(|| Self::new(controller.index().get()))
            .flatten()
    }

    /// How its value is read.
    #[must_use]
    pub const fn value_kind(self) -> RotaryValue {
        match self {
            Self::Speed | Self::Effect | Self::Brake => RotaryValue::Switch,
            Self::HornLevel | Self::WooferLevel | Self::Overdrive => RotaryValue::Level,
            _ => RotaryValue::Speed,
        }
    }

    /// What the two states mean, for the switches (`None` for the others).
    #[must_use]
    pub const fn switch_meaning(self) -> Option<SwitchMeaning> {
        match self {
            Self::Speed => Some(SwitchMeaning::SlowFast),
            Self::Effect => Some(SwitchMeaning::OffOn),
            Self::Brake => Some(SwitchMeaning::RotateStop),
            _ => None,
        }
    }

    /// Whether a Device shall respond to it (§3.2.1): only Rotary Speed. The
    /// others it may (§3.2.2).
    #[must_use]
    pub const fn is_required(self) -> bool {
        matches!(self, Self::Speed)
    }

    /// The value Reset All Controllers sets it to (§3.2.3.1, Table 5, Table 6).
    #[must_use]
    pub const fn default_value(self) -> ControlValue {
        match self {
            Self::Speed | Self::Brake | Self::Overdrive => ControlValue::MIN,
            Self::Effect => ControlValue::MAX,
            Self::HornLevel | Self::WooferLevel => ControlValue::new(0xC800_0000),
            _ => ControlValue::CENTER,
        }
    }
}

#[cfg(test)]
mod tests;
