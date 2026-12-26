//! [`Rate`], the four frame rates MTC can name.

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;
use tutti_music::SmpteFrameRate;

use crate::bits::Bits;

/// How many frames make a second of MTC.
///
/// MTC has a two-bit code with room for four rates. It is sent in the last Quarter Frame of a cycle
/// and in the hours byte of a Full Message (M1 p.53 and T-9). The codes are what
/// [`get`](Self::get) and [`new`](Self::new) use. For rates in general, see
/// [`SmpteFrameRate`].
///
/// # Examples
///
/// ```
/// use tutti_music::SmpteFrameRate;
/// use tutti_universal_sysex::mtc::Rate;
///
/// assert_eq!(Rate::Fps25.get(), 1);
/// assert_eq!(Rate::try_from(SmpteFrameRate::Fps24), Ok(Rate::Fps24));
/// use tutti_midi1::U7;
/// let hours_byte: U7 = Rate::Fps25.hours_byte(13);
/// assert_eq!(Rate::from_hours_byte(hours_byte), (Rate::Fps25, 13));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, WireEnum)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Rate {
    /// Code 0: 24 frames per second, as film.
    #[wire(0)]
    Fps24,
    /// Code 1: 25 frames per second, as European television.
    #[wire(1)]
    Fps25,
    /// Code 2: drop-frame, as North American colour television (RP-004, Time Code Type). It runs at
    /// 29.97 frames a second but labels 30, skipping some labels to keep the clock right.
    #[wire(2)]
    Fps30DropFrame,
    /// Code 3: 30 frames per second, with no labels skipped ("non-drop").
    #[wire(3)]
    Fps30,
}

impl Rate {
    /// Returns how many frame numbers a second of time code counts: 30 for drop-frame too.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// assert_eq!(Rate::Fps25.labels_per_second(), 25);
    /// assert_eq!(Rate::Fps30DropFrame.labels_per_second(), 30);
    /// ```
    #[must_use]
    pub const fn labels_per_second(self) -> u8 {
        match self {
            Self::Fps24 => 24,
            Self::Fps25 => 25,
            Self::Fps30DropFrame | Self::Fps30 => 30,
        }
    }

    /// Returns how many frames a day of time code has.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// assert_eq!(Rate::Fps25.frames_per_day(), 2_160_000);
    /// // 108 labels an hour are skipped.
    /// assert_eq!(Rate::Fps30DropFrame.frames_per_day(), 2_589_408);
    /// ```
    #[must_use]
    pub fn frames_per_day(self) -> u32 {
        // At most 24 * 3600 * 30.
        u32::try_from(SmpteFrameRate::from(self).frames_per_day()).unwrap_or(u32::MAX)
    }

    /// Returns the rate that counts the same frames with no label skipped: 30 for 30 drop-frame,
    /// and any other rate itself.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// assert_eq!(Rate::Fps30DropFrame.to_non_drop(), Rate::Fps30);
    /// assert_eq!(Rate::Fps25.to_non_drop(), Rate::Fps25);
    /// ```
    #[must_use]
    pub const fn to_non_drop(self) -> Self {
        match self {
            Self::Fps30DropFrame => Self::Fps30,
            other => other,
        }
    }

    /// Returns the hours byte `0rrhhhhh` of `hours` at this rate (M1 p.53).
    ///
    /// The rate code `rr` sits above the five hour bits.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// let byte = Rate::Fps25.hours_byte(1);
    /// assert_eq!(byte.get(), 0x21);
    /// assert_eq!(Rate::from_hours_byte(byte), (Rate::Fps25, 1));
    /// ```
    #[must_use]
    pub const fn hours_byte(self, hours: u8) -> U7 {
        Bits::zero()
            .with_field(5, 2, self.get())
            .with_field(0, 5, hours)
            .byte()
    }

    /// Returns the rate and hours of an hours byte, the reverse of
    /// [`hours_byte`](Self::hours_byte).
    ///
    /// The hours are 0 to 31 as written, with no range check.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn from_hours_byte(hours_byte: U7) -> (Self, u8) {
        let bits = Bits::new(hours_byte);
        (Self::ALL[bits.field(5, 2) as usize], bits.field(0, 5))
    }
}

impl From<Rate> for SmpteFrameRate {
    fn from(rate: Rate) -> Self {
        match rate {
            Rate::Fps24 => Self::Fps24,
            Rate::Fps25 => Self::Fps25,
            Rate::Fps30DropFrame => Self::Fps2997Df,
            Rate::Fps30 => Self::Fps30,
        }
    }
}

/// A frame rate that MTC has no code for: any but 24, 25, 29.97 drop-frame and 30.
///
/// Specification: RP-004, section "Full Message", `yy` "Time Code Type".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("MTC has no rate code for {0:?}")]
pub struct RateError(pub SmpteFrameRate);

impl TryFrom<SmpteFrameRate> for Rate {
    type Error = RateError;

    fn try_from(rate: SmpteFrameRate) -> Result<Self, RateError> {
        match rate {
            SmpteFrameRate::Fps24 => Ok(Self::Fps24),
            SmpteFrameRate::Fps25 => Ok(Self::Fps25),
            SmpteFrameRate::Fps2997Df => Ok(Self::Fps30DropFrame),
            SmpteFrameRate::Fps30 => Ok(Self::Fps30),
            _ => Err(RateError(rate)),
        }
    }
}

#[cfg(test)]
mod tests;
