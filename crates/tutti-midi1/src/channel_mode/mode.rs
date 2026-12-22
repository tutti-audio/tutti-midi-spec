//! [`Mode`]: the four MIDI modes, the combinations of Omni and Poly or Mono.

/// A MIDI mode (MIDI 1.0 Detailed Specification, Channel Mode Messages: Modes 1 to 4), the
/// combination of Omni On or Off and Poly or Mono.
///
/// ```
/// use tutti_midi1::channel_mode::Mode;
///
/// assert_eq!(Mode::OmniOffPoly.number(), 3);
/// assert_eq!(Mode::new(4), Some(Mode::OmniOffMono));
/// assert_eq!(Mode::new(5), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Mode {
    /// Mode 1: Omni On, Poly.
    OmniOnPoly,
    /// Mode 2: Omni On, Mono.
    OmniOnMono,
    /// Mode 3: Omni Off, Poly.
    OmniOffPoly,
    /// Mode 4: Omni Off, Mono.
    OmniOffMono,
}

impl Mode {
    /// The mode's number, `1..=4`.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::OmniOnPoly => 1,
            Self::OmniOnMono => 2,
            Self::OmniOffPoly => 3,
            Self::OmniOffMono => 4,
        }
    }

    /// Whether Omni is On, Modes 1 and 2: the receiver takes every channel.
    #[must_use]
    pub const fn is_omni_on(self) -> bool {
        matches!(self, Self::OmniOnPoly | Self::OmniOnMono)
    }

    /// The mode a number names, or `None` outside `1..=4`.
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        match number {
            1 => Some(Self::OmniOnPoly),
            2 => Some(Self::OmniOnMono),
            3 => Some(Self::OmniOffPoly),
            4 => Some(Self::OmniOffMono),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Mode;

    /// MIDI 1.0 Detailed Specification, Channel Mode Messages: Modes 1 and 2 are Omni On.
    #[test]
    fn omni_is_on_in_modes_1_and_2() {
        let on = [1, 2, 3, 4].map(|number| Mode::new(number).unwrap().is_omni_on());
        assert_eq!(on, [true, true, false, false]);
    }
}
