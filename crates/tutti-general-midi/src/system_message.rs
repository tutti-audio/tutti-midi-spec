//! What the reset messages ask of a device (General MIDI 2 section 4.9).
//!
//! "GM System On" tells a device to return to General MIDI's starting settings. "GM System Off"
//! tells it to return to its own settings. The messages are in [`tutti_universal_sysex::gm`].

use tutti_units::Seconds;
use tutti_universal_sysex::gm;

/// How long a device may take to finish a GM2 System On reset: 100 ms (section 4.9.1).
pub const RESET_DEADLINE: Seconds = Seconds::new(0.1);

/// The set of starting settings that a reset message asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// General MIDI System Level 1's starting settings, from GM1 System On (section 4.9.2).
    Level1,
    /// General MIDI 2's starting settings, from GM2 System On (section 4.9.1).
    Level2,
    /// The device's own starting settings, from GM System Off (section 4.9.3).
    ///
    /// A device whose only settings are General MIDI's ignores this message.
    Initialized,
}

impl Status {
    /// Returns the settings that a reset message asks for.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::system_message::Status;
    /// use tutti_universal_sysex::gm;
    ///
    /// assert_eq!(Status::from_mode(gm::Mode::Level2SystemOn), Status::Level2);
    /// ```
    #[must_use]
    pub const fn from_mode(message: gm::Mode) -> Self {
        match message {
            gm::Mode::SystemOn => Self::Level1,
            gm::Mode::Level2SystemOn => Self::Level2,
            gm::Mode::SystemOff => Self::Initialized,
        }
    }

    /// The message a fresh receiver is told to reach this status, or `None` for the status it
    /// starts in.
    #[cfg(feature = "receiver")]
    pub(crate) const fn message(self) -> Option<gm::Mode> {
        match self {
            Self::Level1 => Some(gm::Mode::SystemOn),
            Self::Level2 => Some(gm::Mode::Level2SystemOn),
            Self::Initialized => None,
        }
    }
}

#[cfg(test)]
mod tests;
