//! The 32-bit pitch bend of MIDI 2.0 Pitch Bend messages.

use tutti_units::{Bipolar, RoundFrom};

use crate::scale;
use tutti_midi1::U14;

/// How far a pitch wheel or a single note is bent, as a 32-bit number.
///
/// The middle, [`CENTER`](Self::CENTER), is no bend. Lower numbers bend down and higher numbers
/// bend up. Both the channel's Pitch Bend and Per-Note Pitch Bend use it (M2-104 sections 7.4.11
/// and 7.4.7).
///
/// It is not a MIDI 1.0 bend: the 14-bit middle `0x2000` is far below this middle. Every `u32` is
/// a bend, so no constructor can fail.
///
/// # Examples
///
/// Pushing the wheel fully up:
///
/// ```
/// use tutti_ump::midi2::{BendValue, ChannelVoice};
///
/// let up = ChannelVoice::PitchBend(BendValue::MAX);
/// assert!(matches!(up, ChannelVoice::PitchBend(v) if v > BendValue::CENTER));
/// assert_eq!(BendValue::CENTER.get(), 0x8000_0000);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct BendValue(u32);

impl BendValue {
    /// The lowest bend, `0`.
    pub const MIN: Self = Self(0);

    /// No bend, `0x8000_0000`.
    pub const CENTER: Self = Self(0x8000_0000);

    /// The highest bend, `0xFFFF_FFFF`.
    pub const MAX: Self = Self(u32::MAX);

    /// Creates the bend with the 32 bits `raw`.
    ///
    /// See the example on [`BendValue`].
    #[inline]
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// Returns the 32 bits.
    ///
    /// See the example on [`BendValue`].
    #[inline]
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl BendValue {
    /// Returns the bend as the 14 bits of MIDI 1.0: the top 14 bits (M2-115 section 3.4).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::BendValue;
    ///
    /// assert_eq!(BendValue::CENTER.to_u14().get(), 0x2000);
    /// assert_eq!(BendValue::MAX.to_u14().get(), 0x3FFF);
    /// ```
    #[inline]
    #[must_use]
    pub fn to_u14(self) -> U14 {
        // `>> 18` leaves 14 bits: the mask removes nothing.
        U14::masked((self.0 >> 18) as u16)
    }
}

/// Scales a 14-bit MIDI 1.0 bend up to 32 bits.
///
/// The scaling is Min-Center-Max (M2-115 section 3), so the 14-bit middle `0x2000` becomes
/// [`BendValue::CENTER`]. [`to_u14`](BendValue::to_u14) goes back.
///
/// ```
/// use tutti_ump::midi2::BendValue;
/// use tutti_ump::midi1::U14;
///
/// assert_eq!(BendValue::from(U14::new(0x2000).unwrap()), BendValue::CENTER);
/// ```
impl From<U14> for BendValue {
    #[inline]
    fn from(bend: U14) -> Self {
        Self(scale::upscale(u32::from(bend.get()), 14, 32))
    }
}

impl From<BendValue> for u32 {
    #[inline]
    fn from(bend: BendValue) -> Self {
        bend.0
    }
}

/// Converts the bend to a number from -1.0 (lowest) to +1.0 (highest), rounded to the nearest
/// `f64`.
///
/// [`CENTER`](BendValue::CENTER) is exactly 0.0.
///
/// ```
/// use tutti_ump::midi2::BendValue;
/// use tutti_units::{Bipolar, RoundFrom};
///
/// assert_eq!(Bipolar::round_from(BendValue::new(0)).get(), -1.0);
/// assert_eq!(Bipolar::round_from(BendValue::CENTER).get(), 0.0);
/// assert_eq!(Bipolar::round_from(BendValue::new(u32::MAX)).get(), 1.0);
/// ```
///
/// There is one step fewer above the middle than below, so the two halves use slightly different
/// scales. M2-104 section 7.4.13 gives an equal range of bend up and down.
///
/// With `k = get() - 2^31`, the position is `k / 2^31` below the middle and `k / (2^31 - 1)`
/// from the middle up. Every 32-bit value comes back unchanged through the reverse conversion.
impl RoundFrom<BendValue> for Bipolar {
    #[inline]
    fn round_from(bend: BendValue) -> Self {
        let k = f64::from(bend.0) - f64::from(BendValue::CENTER.0);
        let span = if k < 0.0 {
            f64::from(BendValue::CENTER.0)
        } else {
            f64::from(BendValue::MAX.0 - BendValue::CENTER.0)
        };
        // `k` is on `-2^31..=2^31 - 1` and `span` is the size of its side, so the
        // quotient is on `-1..=1`.
        Bipolar::clamped(k / span)
    }
}

/// Converts a number from -1.0 to +1.0 into the 32-bit bend.
///
/// -1.0, 0.0 and +1.0 are exactly [`MIN`](BendValue::MIN), [`CENTER`](BendValue::CENTER) and
/// [`MAX`](BendValue::MAX):
///
/// ```
/// use tutti_ump::midi2::BendValue;
/// use tutti_units::{Bipolar, RoundFrom};
///
/// assert_eq!(BendValue::round_from(Bipolar::MIN), BendValue::MIN);
/// assert_eq!(BendValue::round_from(Bipolar::NEUTRAL), BendValue::CENTER);
/// assert_eq!(BendValue::round_from(Bipolar::MAX), BendValue::MAX);
/// ```
///
/// The scales are the same two: `2^31 + round(x * 2^31)` below the middle and
/// `2^31 + round(x * (2^31 - 1))` from it up. A half rounds away from zero.
impl RoundFrom<Bipolar> for BendValue {
    #[inline]
    fn round_from(bend: Bipolar) -> Self {
        let x = bend.get();
        let span = if x < 0.0 {
            f64::from(BendValue::CENTER.0)
        } else {
            f64::from(BendValue::MAX.0 - BendValue::CENTER.0)
        };
        // `x` is on `-1..=1`, so the offset is on `-2^31..=2^31 - 1` and the sum on
        // `0..=u32::MAX`.
        let offset = libm::round(x * span) as i64;
        Self((i64::from(BendValue::CENTER.0) + offset) as u32)
    }
}
