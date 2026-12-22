//! The 32-bit pitch bend word of a MIDI 2.0 Pitch Bend or Per-Note Pitch Bend.

use tutti_units::{Bipolar, RoundFrom};

use crate::scale;
use tutti_midi1::U14;

/// The 32-bit value of a MIDI 2.0 Pitch Bend or Per-Note Pitch Bend (M2-104
/// sections 7.4.11 and 7.4.7), centred on [`CENTER`](Self::CENTER).
///
/// Every `u32` is a bend, so there is no refusing constructor. The word is the
/// wire's integer, not a MIDI 1.0 14-bit bend: the raw `0x2000` of a 14-bit
/// centre is far below the centre here.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::BendValue;
/// use tutti_ump::Message;
/// use tutti_ump::midi1::MidiChannel;
///
/// let bend = Message::Midi2ChannelVoice(MidiChannel::MIN.into(), tutti_ump::midi2::ChannelVoice::PitchBend(BendValue::CENTER));
/// assert!(matches!(bend, Message::Midi2ChannelVoice(..)));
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

    /// The bend whose word is `raw`.
    #[inline]
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// The word's 32 bits.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl BendValue {
    /// The bend as 14 bits: the top 14 bits, the downscale of M2-115 section
    /// 3.4 as a plain right shift.
    #[inline]
    #[must_use]
    pub fn to_u14(self) -> U14 {
        // `>> 18` leaves 14 bits: the mask removes nothing.
        U14::masked((self.0 >> 18) as u16)
    }
}

/// A 14-bit pitch bend as the 32-bit word of a MIDI 2.0 Pitch Bend, scaled
/// Min-Center-Max (M2-115 section 3): the 14-bit centre `0x2000` is
/// [`BendValue::CENTER`]. [`to_u14`](BendValue::to_u14) is its right shift
/// back.
///
/// # Examples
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

/// The bend as a number from -1.0 (lowest) to +1.0 (highest), with exactly 0.0 at
/// [`CENTER`](BendValue::CENTER), rounded to the nearest `f64`.
///
/// The range above the centre has one fewer step than the range below it, so the two halves use
/// slightly different scales (M2-104 section 7.4.13 gives an equal range of pitch bend up and
/// down). With `k = get() - 2^31`, the position below the centre is `k / 2^31` and from the
/// centre up it is `k / (2^31 - 1)`. So `0` is `-1.0` and `u32::MAX` is `+1.0`, each exact, and
/// every word comes back unchanged through the conversion the other way.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::BendValue;
/// use tutti_units::{Bipolar, RoundFrom};
///
/// assert_eq!(Bipolar::round_from(BendValue::new(0)).get(), -1.0);
/// assert_eq!(Bipolar::round_from(BendValue::CENTER).get(), 0.0);
/// assert_eq!(Bipolar::round_from(BendValue::new(u32::MAX)).get(), 1.0);
/// ```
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

/// A position on `-1..=1` as the 32-bit word, on the same two scales: `2^31 + round(x * 2^31)`
/// below the centre and `2^31 + round(x * (2^31 - 1))` from it up, a half rounding away from
/// zero. `-1.0`, `0.0` and `+1.0` are [`MIN`](BendValue::MIN), [`CENTER`](BendValue::CENTER) and
/// [`MAX`](BendValue::MAX) exactly.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::BendValue;
/// use tutti_units::{Bipolar, RoundFrom};
///
/// assert_eq!(BendValue::round_from(Bipolar::MIN), BendValue::MIN);
/// assert_eq!(BendValue::round_from(Bipolar::NEUTRAL), BendValue::CENTER);
/// assert_eq!(BendValue::round_from(Bipolar::MAX), BendValue::MAX);
/// ```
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
