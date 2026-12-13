//! [`MtcTimeCode`]: a position at a rate MTC has a code for (M1 p.53, T-9).

use tutti_midi1::U4;
use tutti_midi1::U7;
use tutti_music::SmpteTimecode;

use super::{MtcRate, MtcRateError, QuarterFrameCycle};
use crate::bits::Bits;

/// A time code at a rate that has an MTC code (24, 25, 29.97 drop-frame or 30
/// frames): the labels `hours:minutes:seconds:frames` checked against their
/// ranges, so a value of this type is a position some clock can read. It is
/// what an MTC Full Message and an MMC [`MmcTimeLabel`](crate::machine_control::MmcTimeLabel) both state.
///
/// It is a [`SmpteTimecode`] restricted to a rate with an [`MtcRate`]:
/// [`timecode`](Self::timecode) is the position, for counting frames and reading
/// seconds, and [`rate`](Self::rate) is its rate as the two-bit MTC code it
/// travels as. An MMC [`MmcTimeCode`](crate::machine_control::MmcTimeCode) is a different thing: the five-byte field of
/// RP-013, a label and its tail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "SmpteTimecode", into = "SmpteTimecode")
)]
pub struct MtcTimeCode {
    timecode: SmpteTimecode,
    rate: MtcRate,
}

/// The four labels of a position, each by name so none is written in another's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MtcLabels {
    /// Hours, `0` to `23`.
    pub hours: u8,
    /// Minutes, `0` to `59`.
    pub minutes: u8,
    /// Seconds, `0` to `59`.
    pub seconds: u8,
    /// The frame within the second, below the rate's labels per second.
    pub frames: u8,
}

impl TryFrom<SmpteTimecode> for MtcTimeCode {
    type Error = MtcRateError;

    /// The position of `timecode`, refused when its rate has no MTC code (MTC carries
    /// 24, 25, 29.97 drop and 30 fps only).
    fn try_from(timecode: SmpteTimecode) -> Result<Self, MtcRateError> {
        MtcRate::try_from(timecode.frame_rate()).map(|rate| Self { timecode, rate })
    }
}

impl From<MtcTimeCode> for SmpteTimecode {
    fn from(time: MtcTimeCode) -> Self {
        time.timecode
    }
}

impl MtcTimeCode {
    /// The position `hours:minutes:seconds:frames` at `rate`, or `None` when
    /// `frames` is not below the rate's labels per second.
    #[must_use]
    pub fn new(rate: MtcRate, labels: MtcLabels) -> Option<Self> {
        let MtcLabels {
            hours,
            minutes,
            seconds,
            frames,
        } = labels;
        SmpteTimecode::new(hours, minutes, seconds, frames, rate.into())
            .map(|timecode| Self { timecode, rate })
    }

    /// The position of frame number `count` since `00:00:00:00` at `rate`
    /// ([`SmpteTimecode::from_frame_count`]); hours wrap at 24.
    #[must_use]
    pub fn from_frame_count(count: u64, rate: MtcRate) -> Self {
        Self {
            timecode: SmpteTimecode::from_frame_count(count, rate.into()),
            rate,
        }
    }

    /// The frame rate.
    #[must_use]
    pub const fn rate(self) -> MtcRate {
        self.rate
    }

    /// The time code, for counting frames and reading seconds.
    #[must_use]
    pub const fn timecode(self) -> SmpteTimecode {
        self.timecode
    }

    /// The hours byte `0rrhhhhh` of a Full Message and of an MMC time code: the
    /// rate code over the hours ([`MtcRate::hours_byte`]). The last two Quarter
    /// Frame nibbles are its halves.
    #[must_use]
    pub fn hours_byte(self) -> U7 {
        self.rate().hours_byte(self.timecode.hours())
    }

    /// The position the four bytes `hr mn sc fr` state, with `hr` as
    /// `0rrhhhhh`: the inverse of [`hours_byte`](Self::hours_byte)
    /// ([`MtcRate::from_hours_byte`]).
    #[must_use]
    pub(crate) fn from_hours_byte(hr: U7, mn: U7, sc: U7, fr: U7) -> Option<Self> {
        let (rate, hours) = MtcRate::from_hours_byte(hr);
        Self::new(
            rate,
            MtcLabels {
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
    pub fn cycle(self) -> QuarterFrameCycle {
        let (m, s, f) = (
            self.timecode.minutes(),
            self.timecode.seconds(),
            self.timecode.frames(),
        );
        let hr = self.hours_byte().get();
        let [f, s, m, hr] = [f, s, m, hr].map(|field| {
            let bits = Bits::of(U7::masked(field));
            [bits.field(0, 4), bits.field(4, 3)].map(U4::masked)
        });
        QuarterFrameCycle([f[0], f[1], s[0], s[1], m[0], m[1], hr[0], hr[1]])
    }

    /// The position a completed cycle states, the inverse of [`cycle`](Self::cycle). The
    /// bits the spec reserves are not read: the top bits of each field, and the top bit of
    /// the last piece above its rate code. `None` for a position no clock reads (hour 24,
    /// frame 31).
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
