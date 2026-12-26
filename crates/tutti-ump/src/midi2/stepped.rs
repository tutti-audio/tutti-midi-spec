//! Stepped values and enumerations over the full 32 bits (M2-115 section 5).

use tutti_units::Unit;

use super::ControlValue;

/// How many steps a stepped value or enumeration has: 1 or more.
///
/// A filter with five modes is a stepped value of 5 steps. MIDI 2.0 spreads the steps over the
/// whole 32 bits, so that a knob sweeps through all of them (M2-115 section 5). Use it with
/// [`ControlValue::from_step`] and [`ControlValue::to_step`]. One step is no choice to make, but a
/// device may declare it, and it has a value: the middle of the range.
///
/// A count of 32 or less survives translation to 7 bits best (M2-115 section 5.1).
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::StepCount;
///
/// assert_eq!(StepCount::new(5).map(StepCount::get), Some(5));
/// assert_eq!(StepCount::new(0), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "a step count (at least 1)", valid = |raw| raw >= 1))]
pub struct StepCount(u32);

/// The number of values of 32 bits.
const VALUES: u128 = 1 << 32;

impl ControlValue {
    /// Returns the value that stands for step `step` of `count`, counted from 0.
    ///
    /// It is the middle of the step's share of the range, except that the first step of two is
    /// 0 and the second the top value (M2-115 section 5.1). Returns `None` if `step` is not below
    /// `count`.
    ///
    /// # Examples
    ///
    /// The third of five filter modes, written and read back:
    ///
    /// ```
    /// use tutti_ump::midi2::{ControlValue, StepCount};
    ///
    /// let five = StepCount::new(5).unwrap();
    /// let value = ControlValue::from_step(2, five).unwrap();
    /// assert_eq!(value.to_step(five), 2);
    /// assert_eq!(ControlValue::from_step(5, five), None);
    ///
    /// let two = StepCount::new(2).unwrap();
    /// assert_eq!(ControlValue::from_step(0, two), Some(ControlValue::MIN));
    /// assert_eq!(ControlValue::from_step(1, two), Some(ControlValue::MAX));
    /// ```
    #[must_use]
    pub fn from_step(step: u32, count: StepCount) -> Option<Self> {
        let (step, count) = (u128::from(step), u128::from(count.get()));
        if step >= count {
            return None;
        }
        let value = (VALUES * step).div_ceil(count) + VALUES / (2 * count);
        let value = if count == 2 {
            step * (VALUES - 1)
        } else {
            value
        };
        u32::try_from(value).ok().map(Self::new)
    }

    /// Returns the step of `count` this value selects, from 0.
    ///
    /// Every value in a step's share of the range selects it (M2-115 section 5.2). See
    /// [`from_step`](Self::from_step) for an example.
    #[must_use]
    pub fn to_step(self, count: StepCount) -> u32 {
        // Below `count`, since the value is below the number of values.
        ((u64::from(self.get()) * u64::from(count.get())) >> 32) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(n: u32) -> StepCount {
        StepCount::new(n).unwrap()
    }

    /// M2-115 section 5.1: `TRUNC((range * step + count - 1) / count) + TRUNC(range / (2 *
    /// count))` over a range of 2^32, with 0 and the top value for two steps; section 5.2:
    /// `TRUNC(value * count / range)`, so a step keeps the whole of its share.
    ///
    /// Spec: m2-115/5#1
    #[test]
    fn steps_take_the_middle_of_their_share_of_the_full_range() {
        // ceil(2^32 * 1 / 3) + floor(2^32 / 6).
        assert_eq!(
            ControlValue::from_step(1, count(3)),
            Some(ControlValue::new(1_431_655_766 + 715_827_882))
        );
        assert_eq!(
            ControlValue::from_step(0, count(8)),
            Some(ControlValue::new(1 << 28))
        );
        assert_eq!(
            ControlValue::from_step(7, count(8)),
            Some(ControlValue::new(0xF000_0000))
        );
        assert_eq!(
            ControlValue::from_step(1, count(2)),
            Some(ControlValue::MAX)
        );
        // The share of step 1 of 8 is 2^29 up to 2^30.
        for (raw, step) in [
            (0x1FFF_FFFF, 0),
            (0x2000_0000, 1),
            (0x3FFF_FFFF, 1),
            (0x4000_0000, 2),
            (u32::MAX, 7),
        ] {
            assert_eq!(ControlValue::new(raw).to_step(count(8)), step, "{raw:#x}");
        }
    }

    /// Every step comes back, also after the value is cut to 7 bits and scaled up again, for the
    /// counts section 5.1 calls robust (32 or below); past the count there is no value.
    ///
    /// Spec: m2-115/5#1
    #[test]
    fn a_step_reads_back_through_seven_bits_up_to_32_steps() {
        // One step has the whole range as its share, and the centre as its middle.
        assert_eq!(
            ControlValue::from_step(0, count(1)),
            Some(ControlValue::new(0x8000_0000))
        );
        for n in 1..=32 {
            for step in 0..n {
                let value = ControlValue::from_step(step, count(n)).unwrap();
                assert_eq!(value.to_step(count(n)), step, "{step} of {n}");
                let cut = ControlValue::from(value.to_u7());
                assert_eq!(cut.to_step(count(n)), step, "{step} of {n}, cut");
            }
            assert_eq!(ControlValue::from_step(n, count(n)), None);
        }
        let most = count(u32::MAX);
        assert_eq!(
            ControlValue::from_step(u32::MAX - 1, most),
            Some(ControlValue::MAX)
        );
    }
}
