//! [`Mode`]: the four MIDI modes, the pairs of Omni and Poly or Mono.

/// One of the four MIDI modes (Modes 1 to 4), each a pair of Omni on or off and Poly or Mono.
///
/// *Omni on* means the device listens to every channel. *Mono* means it plays one note at a time.
///
/// # Examples
///
/// A keyboard usually starts in Mode 3, Omni off and Poly:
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
    /// Returns the mode's number, 1 to 4.
    ///
    /// See [`Mode`] for an example.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::OmniOnPoly => 1,
            Self::OmniOnMono => 2,
            Self::OmniOffPoly => 3,
            Self::OmniOffMono => 4,
        }
    }

    /// Returns `true` in Modes 1 and 2, where the device takes every channel.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_mode::Mode;
    ///
    /// assert!(Mode::OmniOnMono.is_omni_on());
    /// assert!(!Mode::OmniOffMono.is_omni_on());
    /// ```
    #[must_use]
    pub const fn is_omni_on(self) -> bool {
        matches!(self, Self::OmniOnPoly | Self::OmniOnMono)
    }

    /// Returns the mode with this number, or `None` outside 1 to 4.
    ///
    /// See [`Mode`] for an example.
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
