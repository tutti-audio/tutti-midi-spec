//! [`TimeCode`]: a position at a rate MTC has a code for (M1 p.53, T-9).

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;
use tutti_music::SmpteTimecode;

use super::{QuarterFrameCycle, Rate, RateError};
use crate::bits::Bits;

/// A time code at a rate that has an MTC code (24, 25, 29.97 drop-frame or 30
/// frames): the labels `hours:minutes:seconds:frames` checked against their
/// ranges and, at drop frame, against the labels the count skips (frames 0 and 1
/// of second 0 in every minute but each tenth; RP-013 p.10, "Drop Frame Notes"),
/// so a value of this type is a position some clock can read. It is
/// what an MTC Full Message and an MMC [`TimeLabel`](crate::machine_control::TimeLabel) both state.
///
/// It is a [`SmpteTimecode`] restricted to a rate with an [`Rate`]:
/// [`timecode`](Self::timecode) is the position, for counting frames and reading
/// seconds, and [`rate`](Self::rate) is its rate as the two-bit MTC code it
/// travels as. An MMC [`StandardTimeCode`](crate::machine_control::StandardTimeCode) is a different thing: the five-byte field of
/// RP-013, a label and its tail.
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

/// The four labels of a position, each by name so none is written in another's place.
///
/// Specification: RP-004, section "Full Message", `hr mn sc fr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Labels {
    /// Hours, `0` to `23`.
    pub hours: u8,
    /// Minutes, `0` to `59`.
    pub minutes: u8,
    /// Seconds, `0` to `59`.
    pub seconds: u8,
    /// The frame within the second, below the rate's labels per second.
    pub frames: u8,
}

/// Why a [`SmpteTimecode`] is no [`TimeCode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum TimeCodeError {
    /// Its rate has no MTC code.
    #[error(transparent)]
    Rate(#[from] RateError),
    /// Drop-frame counting skips its label, so no frame has it.
    #[error("drop-frame counting skips the label {0}")]
    SkippedLabel(SmpteTimecode),
}

impl TryFrom<SmpteTimecode> for TimeCode {
    type Error = TimeCodeError;

    /// The position of `timecode`, refused when its rate has no MTC code (MTC carries
    /// 24, 25, 29.97 drop and 30 fps only) or when drop-frame counting skips its label.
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

    /// The position `hours:minutes:seconds:frames` at `rate`, or, for a label that drop-frame
    /// counting skips, the next label that exists: `00:22:00:02` for `00:22:00:00`. `None` if
    /// a label is out of its range.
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

    /// The position of frame number `count` since `00:00:00:00` at `rate`
    /// ([`SmpteTimecode::from_frame_count`]); hours wrap at 24.
    #[must_use]
    pub fn from_frame_count(count: u64, rate: Rate) -> Self {
        Self {
            timecode: SmpteTimecode::from_frame_count(count, rate.into()),
            rate,
        }
    }

    /// The frame rate.
    #[must_use]
    pub const fn rate(self) -> Rate {
        self.rate
    }

    /// The time code, for counting frames and reading seconds.
    #[must_use]
    pub const fn timecode(self) -> SmpteTimecode {
        self.timecode
    }

    /// The hours byte `0rrhhhhh` of a Full Message and of an MMC time code: the
    /// rate code over the hours ([`Rate::hours_byte`]). The last two Quarter
    /// Frame nibbles are its halves.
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

    /// The eight Quarter Frames that state this position, as a cycle (M1 p.53, T-9): the
    /// pieces in order are the frames low and high, seconds low and high, minutes low and
    /// high, and the hours byte low and high.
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

    /// The position a completed cycle states, the inverse of [`quarter_frames`](Self::quarter_frames). The
    /// bits the spec reserves are not read: the top bits of each field, and the top bit of
    /// the last piece above its rate code. `None` for a position no clock reads (hour 24,
    /// frame 31, a label drop-frame counting skips).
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
