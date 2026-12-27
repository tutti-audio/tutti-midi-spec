//! [`TimeCode`], a position that MTC can carry (M1 p.53, T-9).

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;
use tutti_music::{SmpteFrameRate, SmpteTimecode};

use super::{QuarterFrameCycle, Rate, RateError};
use crate::bits::Bits;

/// A position such as 01:02:03:04, at one of the four frame rates MTC can carry.
///
/// The four numbers (the *labels*: hours, minutes, seconds, frames) are checked, so a `TimeCode` is
/// always a position that a clock can show. Drop-frame counting skips frames 0 and 1 at the start
/// of every minute but each tenth (RP-013 p.10, "Drop Frame Notes"), and those are refused too.
///
/// MTC Full Messages and the Machine Control [`TimeLabel`](crate::machine_control::TimeLabel) both
/// state one. An MMC [`StandardTimeCode`](crate::machine_control::StandardTimeCode) is different:
/// RP-013's five-byte field. To count frames or read seconds, use [`timecode`](Self::timecode).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::mtc::{Rate, TimeCode};
///
/// // One hour and one frame, at 25 frames per second.
/// let position = TimeCode::from_frame_count(25 * 60 * 60 + 1, Rate::Fps25);
/// assert_eq!(position.timecode().hours(), 1);
/// assert_eq!(position.timecode().frames(), 1);
/// ```
///
/// With the `serde` feature it is saved as a [`SmpteTimecode`] and checked when read back.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::mtc::{Rate, TimeCode};
///
/// // 1234 frames at 25 a second are 49 seconds and 9 frames.
/// let time = TimeCode::from_frame_count(1234, Rate::Fps25);
/// assert_eq!(time.rate(), Rate::Fps25);
/// assert_eq!((time.timecode().seconds(), time.timecode().frames()), (49, 9));
/// // The hours byte: the rate's code, 1, above 0 hours.
/// assert_eq!(time.hours_byte().get(), 0x20);
/// assert_eq!(TimeCode::from_cycle(time.quarter_frames()), Some(time));
/// ```
///
/// Specification: RP-004, section "Full Message", `hr mn sc fr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "SmpteTimecode", into = "SmpteTimecode")
)]
pub struct TimeCode {
    timecode: SmpteTimecode,
    rate: Rate,
}

/// The four numbers of a position, each named so that none is put in another's place.
///
/// With the `serde` feature the four numbers are saved as they are. [`TimeCode::new`] is what
/// checks them.
///
/// Specification: RP-004, section "Full Message", `hr mn sc fr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Labels {
    /// Hours, `0` to `23`.
    pub hours: u8,
    /// Minutes, `0` to `59`.
    pub minutes: u8,
    /// Seconds, `0` to `59`.
    pub seconds: u8,
    /// The frame within the second, less than the rate's frames per second.
    pub frames: u8,
}

/// Why a [`SmpteTimecode`] cannot be a [`TimeCode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum TimeCodeError {
    /// Its rate is not one of MTC's four.
    #[error(transparent)]
    Rate(#[from] RateError),
    /// Drop-frame counting skips this position, so no frame has it.
    #[error("drop-frame counting skips the label {0}")]
    SkippedLabel(SmpteTimecode),
}

impl TryFrom<SmpteTimecode> for TimeCode {
    type Error = TimeCodeError;

    /// Converts a [`SmpteTimecode`].
    ///
    /// # Errors
    ///
    /// Returns [`TimeCodeError`] if its rate has no MTC code (MTC carries 24, 25, 29.97 drop-frame
    /// and 30 frames only), or drop-frame counting skips its position.
    fn try_from(timecode: SmpteTimecode) -> Result<Self, TimeCodeError> {
        let rate = Rate::try_from(timecode.frame_rate())?;
        // A skipped label counts as the next one, so its count is another label's.
        let counted =
            SmpteTimecode::from_frame_count(timecode.frame_count(), timecode.frame_rate());
        if counted != timecode {
            return Err(TimeCodeError::SkippedLabel(timecode));
        }
        Ok(Self { timecode, rate })
    }
}

impl From<TimeCode> for SmpteTimecode {
    fn from(time: TimeCode) -> Self {
        time.timecode
    }
}

impl TimeCode {
    /// Returns the position `hours:minutes:seconds:frames` at `rate`, or `None` if a label is
    /// out of its range (`frames` is below the rate's number of frames per second) or is one
    /// that drop-frame counting skips.
    ///
    /// What a skipped label in a message means is up to the document of the message. MTC
    /// (RP-004: Full Message, Quarter Frames, cueing) and the SMF SMPTE Offset (SMF 1.0 section
    /// 3.3) give no rule, so their readers refuse it. Machine Control (RP-013 p.10, Drop Frame
    /// Notes, note 2) and Show Control (RP-002 section 3.2.1, note 2) use the next label that
    /// exists, so their readers take it through [`next_valid`](Self::next_valid).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Labels, Rate, TimeCode};
    ///
    /// let labels = Labels { hours: 1, minutes: 2, seconds: 3, frames: 4 };
    /// assert!(TimeCode::new(Rate::Fps25, labels).is_some());
    /// // 25 frames per second has frames 0 to 24.
    /// assert!(TimeCode::new(Rate::Fps25, Labels { frames: 25, ..labels }).is_none());
    /// // Drop frame has no 00:22:00:00: minute 22 starts at frame 02.
    /// let start = Labels { hours: 0, minutes: 22, seconds: 0, frames: 0 };
    /// assert!(TimeCode::new(Rate::Fps30DropFrame, start).is_none());
    /// assert!(TimeCode::new(Rate::Fps30DropFrame, Labels { frames: 2, ..start }).is_some());
    /// ```
    #[must_use]
    pub fn new(rate: Rate, labels: Labels) -> Option<Self> {
        let Labels {
            hours,
            minutes,
            seconds,
            frames,
        } = labels;
        SmpteTimecode::new(hours, minutes, seconds, frames, rate.into())
            .and_then(|timecode| Self::try_from(timecode).ok())
    }

    /// Like [`new`](Self::new), but moves a position that drop-frame counting skips to the next
    /// one.
    ///
    /// `00:22:00:00` becomes `00:22:00:02`. Returns `None` if a number is out of its range. Machine
    /// Control and Show Control ask for this (see [`new`](Self::new)).
    ///
    /// Specification: RP-013 p.10, "Drop Frame Notes", note 2; RP-002 section 3.2.1, note 2.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Labels, Rate, TimeCode};
    ///
    /// let skipped = Labels { hours: 0, minutes: 22, seconds: 0, frames: 0 };
    /// let next = TimeCode::next_valid(Rate::Fps30DropFrame, skipped).unwrap();
    /// assert_eq!(next.timecode().frames(), 2);
    /// ```
    #[must_use]
    pub fn next_valid(rate: Rate, labels: Labels) -> Option<Self> {
        let Labels {
            hours,
            minutes,
            seconds,
            frames,
        } = labels;
        // A skipped label counts as the next one, and any other as itself.
        SmpteTimecode::new(hours, minutes, seconds, frames, rate.into())
            .map(|timecode| Self::from_frame_count(timecode.frame_count(), rate))
    }

    /// Returns the four numbers of this time code.
    ///
    /// See the example of [`clamped`](Self::clamped).
    #[must_use]
    pub fn labels(self) -> Labels {
        Labels {
            hours: self.timecode.hours(),
            minutes: self.timecode.minutes(),
            seconds: self.timecode.seconds(),
            frames: self.timecode.frames(),
        }
    }

    /// Returns the frames that pass from `00:00:00:00` to this time code.
    ///
    /// See the example of [`clamped`](Self::clamped).
    #[must_use]
    pub fn frame_count(self) -> u64 {
        self.timecode.frame_count()
    }

    /// Creates the time code nearest to `labels` at `rate`, for numbers that need not be one.
    ///
    /// Hours, minutes and seconds past their last value count as the last. A frame number past
    /// the rate counts on into the next second. A label that drop-frame time code skips is the
    /// next label that exists.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Labels, Rate, TimeCode};
    ///
    /// let labels = Labels { hours: 30, minutes: 0, seconds: 0, frames: 25 };
    /// let time = TimeCode::clamped(Rate::Fps25, labels);
    /// assert_eq!(time.labels(), Labels { hours: 23, minutes: 0, seconds: 1, frames: 0 });
    /// ```
    #[must_use]
    pub fn clamped(rate: Rate, labels: Labels) -> Self {
        let in_range = Labels {
            hours: labels.hours.min(23),
            minutes: labels.minutes.min(59),
            seconds: labels.seconds.min(59),
            frames: labels.frames.min(23),
        };
        let base =
            Self::next_valid(rate, in_range).unwrap_or_else(|| Self::from_frame_count(0, rate));
        let past = u64::from(labels.frames - in_range.frames);
        if past == 0 {
            return base;
        }
        // A frame number the rate has is read as its label, which the count alone would miss
        // where labels are skipped.
        Self::next_valid(
            rate,
            Labels {
                frames: labels.frames,
                ..in_range
            },
        )
        .unwrap_or_else(|| Self::from_frame_count(base.frame_count() + past, rate))
    }

    /// Returns the frames from `earlier` to this time code, going the nearer way round midnight,
    /// or `None` for time codes of two rates.
    ///
    /// The count is of frames that passed, so it is not thrown off by the labels drop-frame time
    /// code skips. It is at most half a day either way.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Labels, Rate, TimeCode};
    ///
    /// let at = |hours, frames| {
    ///     let labels = Labels { hours, minutes: 0, seconds: 0, frames };
    ///     TimeCode::new(Rate::Fps25, labels).unwrap()
    /// };
    /// let last = TimeCode::from_frame_count(25 * 86_400 - 1, Rate::Fps25);
    /// assert_eq!(at(0, 1).frames_since(last), Some(2));
    /// assert_eq!(last.frames_since(at(0, 1)), Some(-2));
    /// ```
    #[must_use]
    pub fn frames_since(self, earlier: Self) -> Option<i64> {
        if self.rate() != earlier.rate() {
            return None;
        }
        // A day is under 2.6 million frames.
        let day = SmpteFrameRate::from(self.rate()).frames_per_day() as i64;
        let ahead = (self.frame_count() as i64 - earlier.frame_count() as i64).rem_euclid(day);
        Some(if ahead > day / 2 { ahead - day } else { ahead })
    }

    /// Returns the position of frame number `count`, counted from `00:00:00:00` at `rate`.
    ///
    /// Hours wrap at 24.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn from_frame_count(count: u64, rate: Rate) -> Self {
        Self {
            timecode: SmpteTimecode::from_frame_count(count, rate.into()),
            rate,
        }
    }

    /// Returns the frame rate.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn rate(self) -> Rate {
        self.rate
    }

    /// Returns the position as a [`SmpteTimecode`], to count frames and read seconds.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn timecode(self) -> SmpteTimecode {
        self.timecode
    }

    /// Returns the hours byte `0rrhhhhh` of a Full Message and of an MMC time code.
    ///
    /// See [`Rate::hours_byte`]. The last two Quarter Frames carry its two halves.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn hours_byte(self) -> U7 {
        self.rate().hours_byte(self.timecode.hours())
    }

    /// The position the four bytes `hr mn sc fr` state, with `hr` as
    /// `0rrhhhhh`: the inverse of [`hours_byte`](Self::hours_byte)
    /// ([`Rate::from_hours_byte`]).
    #[must_use]
    pub(crate) fn from_hours_byte(hr: U7, mn: U7, sc: U7, fr: U7) -> Option<Self> {
        let (rate, hours) = Rate::from_hours_byte(hr);
        Self::new(
            rate,
            Labels {
                hours,
                minutes: mn.get(),
                seconds: sc.get(),
                frames: fr.get(),
            },
        )
    }

    /// Returns the eight Quarter Frames that send this position (M1 p.53, T-9).
    ///
    /// In order they are: frames low and high, seconds low and high, minutes low and high, hours
    /// byte low and high.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Rate, TimeCode};
    ///
    /// let position = TimeCode::from_frame_count(1234, Rate::Fps25);
    /// assert_eq!(TimeCode::from_cycle(position.quarter_frames()), Some(position));
    /// ```
    #[must_use]
    pub fn quarter_frames(self) -> QuarterFrameCycle {
        let (m, s, f) = (
            self.timecode.minutes(),
            self.timecode.seconds(),
            self.timecode.frames(),
        );
        let hr = self.hours_byte().get();
        let [f, s, m, hr] = [f, s, m, hr].map(U4::split_byte);
        QuarterFrameCycle([f[0], f[1], s[0], s[1], m[0], m[1], hr[0], hr[1]])
    }

    /// Returns the position a full cycle of Quarter Frames states.
    ///
    /// It is the reverse of [`quarter_frames`](Self::quarter_frames). The bits the
    /// specification reserves are ignored: the top bits of each number, and the top bit of the last
    /// piece above its rate code. Returns `None` for a position no clock shows (hour 24, frame 31,
    /// or one drop-frame counting skips).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn from_cycle(cycle: QuarterFrameCycle) -> Option<Self> {
        let n = &cycle.0;
        // A field's high nibble keeps the bits its field has: 1 of frames, 2 of seconds and
        // minutes, 3 of the hours byte.
        let join = |low: U4, high: U4, width: u8| {
            Bits::zero()
                .with_field(0, 4, low.get())
                .with_field(4, width, high.get())
                .byte()
        };
        let fr = join(n[0], n[1], 1);
        let sc = join(n[2], n[3], 2);
        let mn = join(n[4], n[5], 2);
        let hr = join(n[6], n[7], 3);
        Self::from_hours_byte(hr, mn, sc, fr)
    }
}
