//! [`Timestamp`]: the time of a Jitter Reduction message.

use tutti_units::{Frame, SampleRate, Samples, Seconds};

/// A time in ticks of 1/31250 s, which starts again from 0 about every 2.097 s.
///
/// A packet has only 16 bits for it, so the count *wraps*. That is also why timestamps have no
/// order: which of two is later depends on the wrap. [`since`](Self::since) answers it for two
/// times less than half a wrap (1.048 s) apart.
///
/// M2-104 section 7.2.2.
///
/// # Examples
///
/// ```
/// use tutti_ump::utility::Timestamp;
///
/// assert_eq!(Timestamp::new(31_250).seconds().get(), 1.0);
/// // 3 ticks after 0xFFFE, past the wrap.
/// assert_eq!(Timestamp::new(1).since(Timestamp::new(0xFFFE)), 3);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Timestamp(u16);

impl Timestamp {
    /// Ticks in one second (section 7.2.2.1).
    pub const RATE: SampleRate = SampleRate::new(31_250.0).unwrap();

    /// The ticks before the count starts again: 65 536, or 2.097 s (section 7.2.2.1).
    pub const WRAP: Samples = Samples::new(1 << 16);

    /// Half a wrap: the farthest apart two times can be and still be told apart.
    pub const HALF_WRAP: Samples = Samples::new(1 << 15);

    /// Creates a timestamp from its 16 bits.
    ///
    /// See the example on [`Timestamp`].
    #[must_use]
    pub const fn new(ticks: u16) -> Self {
        Self(ticks)
    }

    /// Returns the 16 bits.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::utility::Timestamp;
    ///
    /// assert_eq!(Timestamp::new(31_250).get(), 31_250);
    /// ```
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    /// Creates a timestamp from a long-running count of ticks, keeping its low 16 bits.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::utility::Timestamp;
    ///
    /// assert_eq!(Timestamp::masked(65_537), Timestamp::new(1));
    /// ```
    #[must_use]
    pub const fn masked(ticks: u64) -> Self {
        Self((ticks & 0xFFFF) as u16)
    }

    /// Returns the ticks from `earlier` to `self`, negative if `self` came first.
    ///
    /// The answer is right when the two are less than half a wrap apart.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::utility::Timestamp;
    ///
    /// assert_eq!(Timestamp::new(10).since(Timestamp::new(4)), 6);
    /// assert_eq!(Timestamp::new(4).since(Timestamp::new(10)), -6);
    /// ```
    #[must_use]
    pub const fn since(self, earlier: Self) -> i16 {
        self.0.wrapping_sub(earlier.0).cast_signed()
    }

    /// Returns the time on a count that never wraps, near the count `running`.
    ///
    /// Use it to turn the 16-bit timestamps you receive into one ever-growing count of ticks (a
    /// [`Frame`]). The answer has this timestamp as its low 16 bits and lies nearest `running`.
    ///
    /// At exactly half a wrap the earlier count wins, as in [`since`](Self::since). If the nearest
    /// count would be before frame 0, the answer is the next one after it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::utility::Timestamp;
    /// use tutti_units::Frame;
    ///
    /// // 2 ticks past the wrap, seen from just before the second wrap.
    /// assert_eq!(Timestamp::new(1).to_frame_near(Frame::new(0x1_FFFE)), Frame::new(0x2_0001));
    /// // One tick before frame 0 does not exist, so the next wrap is taken.
    /// assert_eq!(Timestamp::new(0xFFFF).to_frame_near(Frame::new(5)), Frame::new(0xFFFF));
    /// ```
    #[must_use]
    pub const fn to_frame_near(self, running: Frame) -> Frame {
        let from = running.get();
        let step = self.since(Self::masked(from));
        let behind = step.unsigned_abs() as u64;
        Frame::new(if step >= 0 {
            from.saturating_add(behind)
        } else if behind <= from {
            from - behind
        } else {
            from + (1 << 16) - behind
        })
    }

    /// Returns the ticks as a time. See the example on [`Timestamp`].
    #[must_use]
    pub fn seconds(self) -> Seconds {
        Seconds::new(f64::from(self.0) / Self::RATE.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// section 7.2.2.1: the timestamp is 16 bits of 1/31250 s, so it wraps after 65 536 ticks.
    #[test]
    fn the_wrap_is_two_to_the_sixteen_ticks() {
        assert_eq!(Timestamp::WRAP.get(), 65_536);
        assert_eq!(Timestamp::masked(65_536), Timestamp::new(0));
        let wrap_seconds = Timestamp::WRAP.to_seconds(Timestamp::RATE).get();
        assert!((wrap_seconds - 2.097_152).abs() < 1e-12);
    }

    /// The count nearest a reference has the value's low 16 bits and is within half a wrap.
    #[test]
    fn to_frame_near_is_the_count_with_the_low_bits_within_half_a_wrap() {
        for running in [
            0u64,
            5,
            0x7FFF,
            0x8000,
            0xFFFF,
            0x1_0000,
            0x1_FFFE,
            0x12_3456_7890,
        ] {
            for ticks in [0u16, 1, 0x7FFF, 0x8000, 0x8001, 0xFFFE, 0xFFFF] {
                let near = Timestamp::new(ticks)
                    .to_frame_near(Frame::new(running))
                    .get();
                assert_eq!(near & 0xFFFF, u64::from(ticks));
                // Half a wrap either side, or the next wrap where frame 0 bounds it.
                let distance = near.abs_diff(running);
                assert!(distance <= 0x8000 || (near < 0x1_0000 && running < 0x8000));
            }
        }
    }

    #[test]
    fn to_frame_near_a_tie_is_the_earlier_count() {
        assert_eq!(
            Timestamp::new(0x8000).to_frame_near(Frame::new(0x1_0000)),
            Frame::new(0x0_8000)
        );
    }
}
