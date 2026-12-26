//! Reading a 32-bit controller value as an on/off switch.

use tutti_ump::midi2::ControlValue;

/// A controller value read as a switch with two positions.
///
/// MIDI 2.0 sends a 32-bit number even for a switch. The lower half of the range means one state and
/// the upper half the other (M2-121 sections 6.1.1 and 6.1.2; M2-122 Tables 5 and 6). What the two
/// states mean depends on the control: see [`SwitchMeaning`].
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::two_state::TwoState;
/// use tutti_ump::midi2::ControlValue;
///
/// assert_eq!(TwoState::from(ControlValue::new(0x7FFF_FFFF)), TwoState::Low);
/// assert_eq!(TwoState::from(ControlValue::new(0x8000_0000)), TwoState::High);
/// ```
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
        if value.is_on() { Self::High } else { Self::Low }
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
    /// use tutti_midi_ci_profiles::two_state::TwoState;
    /// use tutti_ump::midi2::ControlValue;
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

/// What the two positions of a switch mean, such as off and on.
///
/// The meanings are those of M2-121 sections 6.1.2.2 to 6.1.2.6 and M2-122 Tables 5 and 6.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::two_state::{SwitchMeaning, TwoState};
///
/// assert_eq!(SwitchMeaning::SlowFast.name(TwoState::Low), "slow");
/// ```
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
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::two_state::{SwitchMeaning, TwoState};
    ///
    /// assert_eq!(SwitchMeaning::OffOn.name(TwoState::High), "on");
    /// ```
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
