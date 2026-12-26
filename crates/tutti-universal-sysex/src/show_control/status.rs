//! The status codes of MSC section 6.7: which a device may send, and what each means.

use super::{CommandFormat, StatusCode};

/// Which part of section 6.7 gives a status code its meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusRange {
    /// `0000`: an error the sender knows nothing more about.
    Unknown,
    /// `0004` to `0FFC`: the meaning depends on the command format and on the manufacturer.
    Manufacturer,
    /// `1000` to `7FFC`: the meaning depends on the command format.
    Format,
    /// `8000` and above: the meaning is the same for every command format.
    Common,
}

impl StatusCode {
    /// Returns which part of the table the code is in.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::show_control::{StatusCode, StatusRange};
    ///
    /// assert_eq!(StatusCode::CHECKSUM_ERROR.range(), StatusRange::Common);
    /// assert_eq!(StatusCode::new(0x1004).unwrap().range(), StatusRange::Format);
    /// ```
    #[must_use]
    pub const fn range(self) -> StatusRange {
        match self.get() {
            0 => StatusRange::Unknown,
            1..=0x0FFF => StatusRange::Manufacturer,
            0x1000..=0x7FFF => StatusRange::Format,
            _ => StatusRange::Common,
        }
    }

    /// Returns a short English name of a code that means the same for every command format, to
    /// show an operator.
    ///
    /// Returns `None` for a code the specification does not name, and for one whose meaning
    /// depends on the format ([`meaning`](Self::meaning)). `80 28` is "initiated" in an ABORT and
    /// "in progress" in a CANCELLED, so its name says only "manual override".
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::show_control::StatusCode;
    ///
    /// assert_eq!(StatusCode::CHECKSUM_ERROR.name(), Some("checksum error"));
    /// ```
    #[must_use]
    pub const fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::UNKNOWN => "unknown error",
            Self::CHECKSUM_ERROR => "checksum error",
            Self::COMPLETING => "completing",
            Self::PAUSED => "paused",
            Self::TERMINATED => "terminated",
            Self::REVERSED => "reversed",
            Self::TIMEOUT => "timeout",
            Self::NOT_STANDING_BY => "not standing by",
            Self::MANUAL_OVERRIDE => "manual override",
            Self::MANUAL_OVERRIDE_IN_PROGRESS => "manual override in progress",
            Self::DEADMAN_INTERLOCK_NOT_ESTABLISHED => "deadman interlock not established",
            Self::SAFETY_INTERLOCK_NOT_ESTABLISHED => "required safety interlock not established",
            Self::UNKNOWN_Q_NUMBER => "unknown cue number",
            Self::UNKNOWN_Q_LIST => "unknown cue list",
            Self::UNKNOWN_Q_PATH => "unknown cue path",
            Self::TOO_MANY_CUES_ACTIVE => "too many cues active",
            Self::CUE_OUT_OF_SEQUENCE => "cue out of sequence",
            Self::INVALID_D1 => "invalid d1 cue data value",
            Self::INVALID_D2 => "invalid d2 cue data value",
            Self::INVALID_D3 => "invalid d3 cue data value",
            Self::INVALID_D4 => "invalid d4 cue data value",
            Self::MANUAL_CUEING_REQUIRED => "manual cueing of playback medium required",
            Self::POWER_FAILURE => "power failure in a subsystem of the device",
            Self::READING_NEW_CUES => "reading new show cues from disk",
            _ => return None,
        })
    }

    /// Returns a short English name of a code whose meaning depends on the command format of the
    /// device that sends it, `1000` to `7FFC`.
    ///
    /// Returns `None` where the specification names none for `format`: any other code, and
    /// all-types.
    ///
    /// # Examples
    ///
    /// The same code means another thing from a sound device:
    ///
    /// ```
    /// use tutti_universal_sysex::show_control::{CommandFormat, StatusCode};
    ///
    /// let code = StatusCode::new(0x1008).unwrap();
    /// assert_eq!(code.meaning(CommandFormat::Sound), Some("amplifier overload"));
    /// assert_eq!(code.meaning(CommandFormat::H2o), Some("water low"));
    /// ```
    #[must_use]
    pub fn meaning(self, format: CommandFormat) -> Option<&'static str> {
        // The formats of a category share a block of sixteen; 7F, all-types, is in none.
        Some(match (format.get(), self.get()) {
            (0x00..=0x0F, 0x1004) => "position motor failure",
            (0x00..=0x0F, 0x1008) => "scroller motor failure",
            (0x00..=0x0F, 0x100C) => "strobe not charged",
            (0x00..=0x0F, 0x1010) => "laser safety interlock not established",
            (0x10..=0x1F, 0x1004) => "amplifier failure",
            (0x10..=0x1F, 0x1008) => "amplifier overload",
            (0x20..=0x2F, 0x1004) => "motor failure",
            (0x20..=0x2F, 0x1008) => "limit switch inhibiting movement",
            (0x20..=0x2F, 0x100C) => "unequal movement in a system of several sections",
            (0x20..=0x2F, 0x1010) => "servo failure",
            (0x30..=0x3F, 0x1004) => "sync lost",
            (0x30..=0x3F, 0x1008) => "time code lost",
            (0x40..=0x4F, 0x1004) => "film tension lost",
            (0x40..=0x4F, 0x1008) => "lamp failure",
            (0x50..=0x5F, 0x1004) => "hydraulic oil low",
            (0x50..=0x5F, 0x1008) => "water low",
            (0x50..=0x5F, 0x100C) => "carbon dioxide low",
            (0x50..=0x5F, 0x1010) => "excess gas detected",
            (0x50..=0x5F, 0x1014) => "gas pilot out",
            (0x50..=0x5F, 0x1018) => "improper conditions for gas ignition",
            (0x50..=0x5F, 0x101C) => "smoke or fog fluid low",
            (0x50..=0x5F, 0x1104) => "invalid switch number",
            (0x50..=0x5F, 0x1108) => "latch setting system inoperative",
            (0x50..=0x5F, 0x1204) => "burned out cue light",
            (0x60..=0x6F, 0x1004) => "charge not loaded",
            (0x60..=0x6F, 0x1008) => "atmosphere prohibits discharge",
            _ => return None,
        })
    }
}

/// What became of a cue, as a CANCELLED says it (MSC section 5, CANCELLED).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::show_control::{Disposition, StatusCode};
///
/// assert_eq!(StatusCode::from(Disposition::Paused), StatusCode::PAUSED);
/// assert_eq!(Disposition::try_from(StatusCode::CHECKSUM_ERROR), Err(StatusCode::CHECKSUM_ERROR));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Disposition {
    /// The cue runs to its end; a COMPLETE follows.
    Completing,
    /// The cue is stopped and may go on later.
    Paused,
    /// The cue is stopped and will not go on.
    Terminated,
    /// The cue is put back as it was before it began.
    Reversed,
    /// The cue is not in standby and is not running.
    NotStandingBy,
    /// The device's operator has taken over.
    ManualOverride,
}

impl From<Disposition> for StatusCode {
    fn from(disposition: Disposition) -> Self {
        match disposition {
            Disposition::Completing => Self::COMPLETING,
            Disposition::Paused => Self::PAUSED,
            Disposition::Terminated => Self::TERMINATED,
            Disposition::Reversed => Self::REVERSED,
            Disposition::NotStandingBy => Self::NOT_STANDING_BY,
            Disposition::ManualOverride => Self::MANUAL_OVERRIDE,
        }
    }
}

impl TryFrom<StatusCode> for Disposition {
    type Error = StatusCode;

    fn try_from(status: StatusCode) -> Result<Self, StatusCode> {
        Ok(match status {
            StatusCode::COMPLETING => Self::Completing,
            StatusCode::PAUSED => Self::Paused,
            StatusCode::TERMINATED => Self::Terminated,
            StatusCode::REVERSED => Self::Reversed,
            StatusCode::NOT_STANDING_BY => Self::NotStandingBy,
            StatusCode::MANUAL_OVERRIDE => Self::ManualOverride,
            other => return Err(other),
        })
    }
}

/// Why a device refuses or gives up a cue: a status an ABORT may be sent with.
///
/// It is every [`StatusCode`] but the four that say only what became of a cancelled cue
/// (completing, paused, terminated, reversed) and timeout, which a controller keeps to itself and
/// never sends (MSC sections 6.4.2 and 6.7).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::show_control::{Refusal, StatusCode};
///
/// assert_eq!(Refusal::new(StatusCode::TIMEOUT), None);
/// assert!(Refusal::new(StatusCode::UNKNOWN_Q_NUMBER).is_some());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Refusal(StatusCode);

impl Refusal {
    /// Returns `status` as a reason to abort, or `None` if no ABORT is sent with it.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn new(status: StatusCode) -> Option<Self> {
        match status {
            StatusCode::COMPLETING
            | StatusCode::PAUSED
            | StatusCode::TERMINATED
            | StatusCode::REVERSED
            | StatusCode::TIMEOUT => None,
            _ => Some(Self(status)),
        }
    }

    pub(crate) const INVALID_D1: Self = Self(StatusCode::INVALID_D1);
    pub(crate) const INVALID_D3: Self = Self(StatusCode::INVALID_D3);

    /// Returns whether an ABORT that answers a STANDBY may say this: the status tables of
    /// section 6.7 name the messages each code answers, and give "manual override in
    /// progress" to GO_2PC alone, though section 6.4.5 has a device in override send it for
    /// both.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::show_control::{Refusal, StatusCode};
    ///
    /// let unknown = Refusal::new(StatusCode::UNKNOWN_Q_NUMBER).unwrap();
    /// assert!(unknown.answers_standby() && !unknown.answers_go());
    /// ```
    #[must_use]
    pub const fn answers_standby(self) -> bool {
        !matches!(
            self.0,
            StatusCode::NOT_STANDING_BY | StatusCode::MANUAL_OVERRIDE_IN_PROGRESS
        )
    }

    /// Returns whether an ABORT that answers a GO_2PC may say this (section 6.7).
    ///
    /// See [`answers_standby`](Self::answers_standby).
    #[must_use]
    pub const fn answers_go(self) -> bool {
        !matches!(
            self.0,
            StatusCode::UNKNOWN_Q_NUMBER
                | StatusCode::UNKNOWN_Q_LIST
                | StatusCode::UNKNOWN_Q_PATH
                | StatusCode::CUE_OUT_OF_SEQUENCE
                | StatusCode::MANUAL_CUEING_REQUIRED
        )
    }

    /// The status sent.
    #[must_use]
    pub const fn status(self) -> StatusCode {
        self.0
    }
}
