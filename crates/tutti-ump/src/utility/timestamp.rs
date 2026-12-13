//! [`Timestamp`]: a JR Timestamp or JR Clock value.

use tutti_units::{Frame, SampleRate, Samples, Seconds};

/// A JR Timestamp or JR Clock value (M2-104 section 7.2.2): ticks of 1/31250 s in 16
/// bits, so the count wraps every 2.097 s.
///
/// Timestamps wrap around, so they have no order: which of two values is later depends on
/// the wrap. Use [`since`](Self::since) to find how far apart two are; its signed answer is
/// right for values under half a wrap (1.048 s) apart.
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
    /// The tick rate, ticks a second (section 7.2.2.1).
    pub const RATE: SampleRate = SampleRate::new(31_250.0).unwrap();

    /// The length of the wrap: 65 536 ticks, 2.097 s at [`RATE`](Self::RATE) (section 7.2.2.1: the
    /// timestamp is 16 bits).
    pub const WRAP: Samples = Samples::new(1 << 16);

    /// Half of [`WRAP`](Self::WRAP): the largest step [`since`](Self::since) and
    /// [`to_frame_near`](Self::to_frame_near) read unambiguously, the one below which a timestamp's 16 bits name
    /// one running count.
    pub const HALF_WRAP: Samples = Samples::new(1 << 15);

    /// The value of `ticks` ticks.
    #[must_use]
    pub const fn new(ticks: u16) -> Self {
        Self(ticks)
    }

    /// The 16 bits on the wire.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    /// The value of a running count of `ticks`: its low 16 bits, as the wire
    /// wraps it.
    #[must_use]
    pub const fn masked(ticks: u64) -> Self {
        Self((ticks & 0xFFFF) as u16)
    }

    /// The signed step from `earlier` to `self`, across the wrap: positive when
    /// `self` is the later of two values less than half a wrap apart.
    #[must_use]
    pub const fn since(self, earlier: Self) -> i16 {
        self.0.wrapping_sub(earlier.0).cast_signed()
    }

    /// Returns the position on a continuous tick count (a [`Frame`]) that this timestamp
    /// refers to, assuming it is within half a wrap (about 1.05 s) of `running`. Use it to
    /// extend the 16-bit timestamps into an ever-growing count.
    ///
    /// The result is the frame whose low 16 bits are this value and that lies nearest
    /// `running`; a tie, exactly half a wrap, is the earlier, as [`since`](Self::since) gives
    /// it. A clock that sees only the 16 bits counts the wraps itself, and this places a value
    /// on the count it keeps. Where the nearest count would be before frame 0, it is the next
    /// one after it.
    ///
    /// ```
    /// use tutti_ump::utility::Timestamp;
    /// use tutti_units::Frame;
    ///
    /// // 2 ticks past the wrap, seen from a count just before the second wrap.
    /// assert_eq!(Timestamp::new(1).to_frame_near(Frame::new(0x1_FFFE)), Frame::new(0x2_0001));
    /// // 0xFFFF seen from 5: one tick before frame 0 is no frame, so the next wrap's.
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

    /// The time the ticks take.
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
