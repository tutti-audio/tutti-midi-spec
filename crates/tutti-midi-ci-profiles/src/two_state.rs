//! The two-state reading of a 32-bit controller value.

use tutti_ump::channel_voice::ControlValue;

/// A controller value read as a switch: the lower half of the range is one
/// state, the upper half the other (M2-121 §6.1.1, §6.1.2; M2-122 Table 5,
/// Table 6). What the two states mean is the control's [`SwitchMeaning`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TwoState {
    /// `0x00000000` to `0x7FFFFFFF`.
    Low,
    /// `0x80000000` to `0xFFFFFFFF`.
    High,
}

/// Reads a controller value as a state: the upper half of the range is [`High`](TwoState::High).
impl From<ControlValue> for TwoState {
    fn from(value: ControlValue) -> Self {
        if value.get() >= ControlValue::CENTER.get() {
            Self::High
        } else {
            Self::Low
        }
    }
}

impl TwoState {
    /// Returns the value a sender should use for this state: `0x00000000` or `0xFFFFFFFF`,
    /// the end of its half. M2-122 Table 5 recommends these; M2-121 §6.1 defines only the
    /// ranges, so for the Drawbar Organ they are a choice of this crate.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::TwoState;
    /// use tutti_ump::channel_voice::ControlValue;
    ///
    /// assert_eq!(TwoState::from(ControlValue::new(0x8000_0000)), TwoState::High);
    /// assert_eq!(TwoState::Low.value(), ControlValue::new(0));
    /// ```
    #[must_use]
    pub const fn value(self) -> ControlValue {
        match self {
            Self::Low => ControlValue::new(0),
            Self::High => ControlValue::MAX,
        }
    }
}

/// What the two states of a switch control mean (M2-121 §6.1.2.2 to
/// §6.1.2.6; M2-122 Table 5, Table 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwitchMeaning {
    /// The low half is off and the high half is on.
    OffOn,
    /// The low half is normal and the high half is soft.
    NormalSoft,
    /// The low half is slow and the high half is fast.
    SlowFast,
    /// The low half is rotate and the high half is stop.
    RotateStop,
    /// The low half is the 2nd harmonic and the high half is the 3rd.
    SecondThirdHarmonic,
}

impl SwitchMeaning {
    /// Returns the name that `state` has under this meaning, such as `"off"` or `"soft"`.
    #[must_use]
    pub const fn name(self, state: TwoState) -> &'static str {
        match (self, state) {
            (Self::OffOn, TwoState::Low) => "off",
            (Self::OffOn, TwoState::High) => "on",
            (Self::NormalSoft, TwoState::Low) => "normal",
            (Self::NormalSoft, TwoState::High) => "soft",
            (Self::SlowFast, TwoState::Low) => "slow",
            (Self::SlowFast, TwoState::High) => "fast",
            (Self::RotateStop, TwoState::Low) => "rotate",
            (Self::RotateStop, TwoState::High) => "stop",
            (Self::SecondThirdHarmonic, TwoState::Low) => "2nd harmonic",
            (Self::SecondThirdHarmonic, TwoState::High) => "3rd harmonic",
        }
    }
}

#[cfg(test)]
mod tests;
