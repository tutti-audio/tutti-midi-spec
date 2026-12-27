//! The Rotary Speaker Profile: the controls of a spinning organ speaker.
//!
//! A rotary speaker spins a horn and a drum to give an organ its swirling sound. While this Profile
//! is on for a Channel, fourteen *Registered Controllers*, numbered knobs with an agreed meaning,
//! set the speaker (M2-122 section 3.2, Tables 5 and 6). [`RegisteredController`] is that table:
//! the controller, how its value is read and its default. This crate only describes the controls;
//! your program connects them to its own sound.
//!
//! [`Profile::is_enabled_on`](crate::common::Profile::is_enabled_on) says whether another device
//! has the Profile on for a Channel.

use tutti_midi_derive::WireEnum;
use tutti_midi_receiver::{Parameter, ResetList, ResetValues, Unlisted};
use tutti_midi1::U7;
use tutti_midi1::parameter_number::Rpn;
use tutti_ump::midi2::ControlValue;

use crate::common::level_one;
use crate::two_state::SwitchMeaning;
use tutti_midi_ci::profile_configuration::id;

/// The Profile itself (M2-122 §3.1, Table 4): a single level, so a single
/// [`id::Id`], [`Profile::PROFILE_ID`](crate::common::Profile::PROFILE_ID).
///
/// The Rotary Speaker Profile has no values of this type; it only carries the Profile Id
/// and the `is_enabled_on` check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Profile {}

/// The Profile Number Bank (M2-122 Table 4).
const PROFILE_BANK: U7 = U7::new(0x22).unwrap();
/// The Profile Number.
const PROFILE_NUMBER: U7 = U7::new(0x00).unwrap();

impl crate::common::Profile for Profile {
    /// The Profile Id (M2-122 §3.1, Table 4): bank `0x22`, number `0x00`, version
    /// `0x01`, level `0x01`. The Profile works on a Channel, so only a channel address counts.
    const PROFILE_ID: id::Id = level_one(PROFILE_BANK, PROFILE_NUMBER);
}

/// How the value of a Rotary Speaker controller is read (M2-122 Table 5, Table 6, the Value Range
/// column).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueRange {
    /// A two-state switch: [`TwoState`](crate::two_state::TwoState) of this meaning.
    Switch(SwitchMeaning),
    /// `0x00000000` to `0xFFFFFFFF`, slowest to fastest.
    Speed,
    /// `0x00000000` to `0xFFFFFFFF`, off to full.
    Level,
}

/// One knob of the rotary speaker (M2-122 section 3.2).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::rotary_speaker::RegisteredController;
///
/// assert_eq!(RegisteredController::Speed.controller().index().get(), 0x20);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, WireEnum)]
pub enum RegisteredController {
    /// Rotary Speed (Registered Controller `0x60 0x20`): slow (chorale) or fast (tremolo). The one
    /// controller a Device shall respond to (§3.2.1); it may also read it as
    /// continuous.
    #[wire(0x20)]
    Speed,
    /// Rotary Effect (Registered Controller `0x60 0x21`): off or on.
    #[wire(0x21)]
    Effect,
    /// Rotary Brake (Registered Controller `0x60 0x22`): rotate or stop.
    #[wire(0x22)]
    Brake,
    /// Horn Slow Speed (Registered Controller `0x60 0x23`).
    #[wire(0x23)]
    HornSlowSpeed,
    /// Horn Fast Speed (Registered Controller `0x60 0x24`).
    #[wire(0x24)]
    HornFastSpeed,
    /// Woofer Slow Speed (Registered Controller `0x60 0x25`).
    #[wire(0x25)]
    WooferSlowSpeed,
    /// Woofer Fast Speed (Registered Controller `0x60 0x26`).
    #[wire(0x26)]
    WooferFastSpeed,
    /// Horn Accelerate Time (Registered Controller `0x60 0x27`).
    #[wire(0x27)]
    HornAccelerateTime,
    /// Horn Decelerate Time (Registered Controller `0x60 0x28`).
    #[wire(0x28)]
    HornDecelerateTime,
    /// Woofer Accelerate Time (Registered Controller `0x60 0x29`).
    #[wire(0x29)]
    WooferAccelerateTime,
    /// Woofer Decelerate Time (Registered Controller `0x60 0x2A`).
    #[wire(0x2a)]
    WooferDecelerateTime,
    /// Horn Level (Registered Controller `0x60 0x2B`).
    #[wire(0x2b)]
    HornLevel,
    /// Woofer Level (Registered Controller `0x60 0x2C`).
    #[wire(0x2c)]
    WooferLevel,
    /// Rotary Overdrive Amount (Registered Controller `0x60 0x2D`).
    #[wire(0x2d)]
    Overdrive,
}

impl Profile {
    /// The list a receiver follows while this Profile is on, for
    /// [`set_reset_lists`](tutti_midi_receiver::Receiver::set_reset_lists).
    ///
    /// Reset All Controllers sets every control to its
    /// [`default_value`](RegisteredController::default_value) (M2-122 §3.2.3.1), whatever its own
    /// value is. The Control Changes are RP-015's. A receiver keeps the values as parameters, so
    /// it needs room for one of each on the channel.
    pub const RESET_LIST: ResetList = ResetList {
        controllers: &[],
        parameters: &PARAMETERS,
        settings: &[],
        unlisted: Unlisted::Rp015,
        values: ResetValues::Any,
    };
}

/// Each control of the Profile at its default, as a receiver keeps it.
const PARAMETERS: [(Parameter, ControlValue); RegisteredController::ALL.len()] = {
    let first = RegisteredController::ALL[0];
    let mut all = [(parameter(first), ControlValue::MIN); RegisteredController::ALL.len()];
    let mut index = 0;
    while index < all.len() {
        let control = RegisteredController::ALL[index];
        all[index] = (parameter(control), control.default_value());
        index += 1;
    }
    all
};

const fn parameter(control: RegisteredController) -> Parameter {
    Parameter::registered(control.controller()).expect("bank 0x60 is no channel value")
}

/// The bank of every Registered Controller of the Profile.
const BANK: U7 = U7::new(0x60).unwrap();

impl RegisteredController {
    /// Returns the Registered Controller that sets the control.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::rotary_speaker::RegisteredController;
    ///
    /// let controller = RegisteredController::Brake.controller();
    /// assert_eq!(RegisteredController::from_controller(controller), Some(RegisteredController::Brake));
    /// ```
    #[must_use]
    pub const fn controller(self) -> Rpn {
        Rpn::new(BANK, U7::masked(self.get()))
    }

    /// Returns the control that a Registered Controller sets, or `None` if it sets none.
    ///
    /// # Examples
    ///
    /// See the example on [`controller`](Self::controller).
    #[must_use]
    pub fn from_controller(controller: Rpn) -> Option<Self> {
        (controller.bank() == BANK)
            .then(|| Self::new(controller.index().get()))
            .flatten()
    }

    /// Returns how the control's value is read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::rotary_speaker::{RegisteredController, ValueRange};
    /// use tutti_midi_ci_profiles::two_state::SwitchMeaning;
    ///
    /// assert_eq!(
    ///     RegisteredController::Speed.value_kind(),
    ///     ValueRange::Switch(SwitchMeaning::SlowFast)
    /// );
    /// ```
    #[must_use]
    pub const fn value_kind(self) -> ValueRange {
        match self {
            Self::Speed => ValueRange::Switch(SwitchMeaning::SlowFast),
            Self::Effect => ValueRange::Switch(SwitchMeaning::OffOn),
            Self::Brake => ValueRange::Switch(SwitchMeaning::RotateStop),
            Self::HornLevel | Self::WooferLevel | Self::Overdrive => ValueRange::Level,
            _ => ValueRange::Speed,
        }
    }

    /// Returns `true` if a Device shall respond to it (§3.2.1): only Rotary Speed. The
    /// others it may (§3.2.2).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::rotary_speaker::RegisteredController;
    ///
    /// assert!(RegisteredController::Speed.is_required());
    /// assert!(!RegisteredController::Effect.is_required());
    /// ```
    #[must_use]
    pub const fn is_required(self) -> bool {
        matches!(self, Self::Speed)
    }

    /// The value Reset All Controllers sets it to (§3.2.3.1, Table 5, Table 6).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::rotary_speaker::RegisteredController;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert_eq!(RegisteredController::Effect.default_value(), ControlValue::MAX);
    /// ```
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
