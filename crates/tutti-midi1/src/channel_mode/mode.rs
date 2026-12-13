//! [`ChannelMode`]: the four MIDI modes, the combinations of Omni and Poly or Mono.

/// A MIDI mode (MIDI 1.0 Detailed Specification, Channel Mode Messages: Modes 1 to 4), the
/// combination of Omni On or Off and Poly or Mono.
///
/// ```
/// use tutti_midi1::channel_mode::ChannelMode;
///
/// assert_eq!(ChannelMode::OmniOffPoly.number(), 3);
/// assert_eq!(ChannelMode::new(4), Some(ChannelMode::OmniOffMono));
/// assert_eq!(ChannelMode::new(5), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ChannelMode {
    /// Mode 1: Omni On, Poly.
    OmniOnPoly,
    /// Mode 2: Omni On, Mono.
    OmniOnMono,
    /// Mode 3: Omni Off, Poly.
    OmniOffPoly,
    /// Mode 4: Omni Off, Mono.
    OmniOffMono,
}

impl ChannelMode {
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
