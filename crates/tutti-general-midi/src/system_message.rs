//! What the GM System Messages ([`tutti_universal_sysex::gm`]) ask of a device (General MIDI 2
//! section 4.9).

use tutti_units::Seconds;
use tutti_universal_sysex::gm;

/// How long after GM2 System On a device completes the reset (section 4.9.1): 100 ms.
pub const RESET_DEADLINE: Seconds = Seconds::new(0.1);

/// The status a GM System message puts a device in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// The initial General MIDI System Level 1 status: GM1 System On (section 4.9.2).
    Level1,
    /// The initial General MIDI 2 status: GM2 System On (section 4.9.1).
    Level2,
    /// The device's own initialized mode: GM System Off (section 4.9.3). A device that has no
    /// initialized mode but General MIDI ignores the message.
    Initialized,
}

impl Status {
    /// The status `message` puts a device in.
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
