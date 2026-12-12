//! [`MtcTimeCode`]: a position at a rate MTC has a code for (M1 p.53, T-9).

use tutti_music::SmpteTimecode;
use tutti_ump::{U4, U7};

use super::{MtcRate, MtcRateError, QuarterFrameCycle};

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
pub struct MtcTimeCode(SmpteTimecode);

impl TryFrom<SmpteTimecode> for MtcTimeCode {
    type Error = MtcRateError;

    /// The position of `timecode`, refused when its rate has no MTC code (MTC carries
    /// 24, 25, 29.97 drop and 30 fps only).
    fn try_from(timecode: SmpteTimecode) -> Result<Self, MtcRateError> {
        MtcRate::try_from(timecode.frame_rate()).map(|_| Self(timecode))
    }
}

impl From<MtcTimeCode> for SmpteTimecode {
    fn from(time: MtcTimeCode) -> Self {
        time.0
    }
}

impl MtcTimeCode {
    /// The position `hours:minutes:seconds:frames` at `rate`, or `None` when
    /// `frames` is not below the rate's labels per second.
    #[must_use]
    pub fn new(rate: MtcRate, hours: u8, minutes: u8, seconds: u8, frames: u8) -> Option<Self> {
        SmpteTimecode::new(hours, minutes, seconds, frames, rate.into()).map(Self)
    }

    /// The position of frame number `count` since `00:00:00:00` at `rate`
    /// ([`SmpteTimecode::from_frame_count`]); hours wrap at 24.
    #[must_use]
    pub fn from_frame_count(count: u64, rate: MtcRate) -> Self {
        Self(SmpteTimecode::from_frame_count(count, rate.into()))
    }

    /// The frame rate.
    ///
    /// # Panics
    ///
    /// Never: every constructor refuses a rate without an MTC code.
    #[must_use]
    pub fn rate(self) -> MtcRate {
        MtcRate::try_from(self.0.frame_rate())
            .expect("an MtcTimeCode holds a rate with an MTC code")
    }

    /// The time code, for counting frames and reading seconds.
    #[must_use]
    pub const fn timecode(self) -> SmpteTimecode {
        self.0
    }

    /// The hours byte `0rrhhhhh` of a Full Message and of an MMC time code: the
    /// rate code over the hours ([`MtcRate::hours_byte`]). The last two Quarter
    /// Frame nibbles are its halves.
    #[must_use]
    pub fn hours_byte(self) -> U7 {
        self.rate().hours_byte(self.0.hours())
    }

    /// The position the four bytes `hr mn sc fr` state, with `hr` as
    /// `0rrhhhhh`: the inverse of [`hours_byte`](Self::hours_byte)
    /// ([`MtcRate::from_hours_byte`]).
    #[must_use]
    pub(crate) fn from_hours_byte(hr: U7, mn: U7, sc: U7, fr: U7) -> Option<Self> {
        let (rate, hours) = MtcRate::from_hours_byte(hr);
        Self::new(rate, hours, mn.get(), sc.get(), fr.get())
    }

    /// The eight Quarter Frames that state this position, as a cycle (M1 p.53, T-9): the
    /// pieces in order are the frames low and high, seconds low and high, minutes low and
    /// high, and the hours byte low and high.
    #[must_use]
    pub fn cycle(self) -> QuarterFrameCycle {
        let (m, s, f) = (self.0.minutes(), self.0.seconds(), self.0.frames());
        let hr = self.hours_byte().get();
        QuarterFrameCycle(
            [
                f & 0x0F,
                f >> 4,
                s & 0x0F,
                s >> 4,
                m & 0x0F,
                m >> 4,
                hr & 0x0F,
                hr >> 4,
            ]
            .map(U4::masked),
        )
    }

    /// The position a completed cycle states, the inverse of [`cycle`](Self::cycle). The
    /// bits the spec reserves are not read: the top bits of each field, and the top bit of
    /// the last piece above its rate code. `None` for a position no clock reads (hour 24,
    /// frame 31).
    #[must_use]
    pub fn from_cycle(cycle: QuarterFrameCycle) -> Option<Self> {
        let n = &cycle.0;
        let frames = n[0].get() | ((n[1].get() & 0x01) << 4);
        let seconds = n[2].get() | ((n[3].get() & 0x03) << 4);
        let minutes = n[4].get() | ((n[5].get() & 0x03) << 4);
        let hours_byte = n[6].get() | ((n[7].get() & 0x07) << 4);
        let [hr, mn, sc, fr] = [hours_byte, minutes, seconds, frames].map(U7::masked);
        Self::from_hours_byte(hr, mn, sc, fr)
    }
}
