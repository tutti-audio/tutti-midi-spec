//! The 32-bit data word of a MIDI 2.0 controller, pressure or per-note message.

use tutti_units::{Normalized, RoundFrom};

use crate::scale;
use tutti_midi1::{U7, U14};

/// The 32-bit value of a MIDI 2.0 Control Change, Channel or Polyphonic
/// Pressure, Registered or Assignable Controller, or Per-Note Controller
/// (M2-104 section 7.4).
///
/// Every `u32` is a value, so there is no refusing constructor, as for
/// [`Velocity`](crate::midi2::Velocity). The word is the wire's integer, not
/// a MIDI 1.0 value: `127` as a raw word is nearly zero.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::ControlValue;
/// use tutti_ump::midi1::control_change::ControllerNumber;
/// use tutti_ump::Message;
/// use tutti_ump::midi1::MidiChannel;
///
/// let half = ControlValue::new(0x8000_0000);
/// let cc = Message::Midi2ChannelVoice(
///     MidiChannel::MIN.into(),
///     tutti_ump::midi2::ChannelVoice::ControlChange { controller: ControllerNumber::CHANNEL_VOLUME, value: half },
/// );
/// assert!(matches!(cc, Message::Midi2ChannelVoice(..)));
/// assert_eq!(ControlValue::MAX.get(), u32::MAX);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct ControlValue(u32);

impl ControlValue {
    /// Value 0.
    pub const MIN: Self = Self(0);

    /// The centre of the range, `0x8000_0000`: where a 7-bit 64 upscales to.
    pub const CENTER: Self = Self(0x8000_0000);

    /// Value `0xFFFF_FFFF`.
    pub const MAX: Self = Self(u32::MAX);

    /// The value whose word is `raw`.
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

impl ControlValue {
    /// Converts the 14-bit MIDI 1.0 data of Registered Controller `index` to the 32-bit
    /// value of a MIDI 2.0 message (M2-115 section 4.1): zero-extended for an index of 0 to
    /// 31 in every bank, scaled Min-Center-Max otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::midi1::{U7, U14};
    ///
    /// let data = U14::new(0x2000).unwrap();
    /// // Index 1 is in 0 to 31: the 14 bits go to the top of the word unchanged.
    /// let low = ControlValue::from_registered(U7::new(1).unwrap(), data);
    /// assert_eq!(low.get(), 0x2000 << 18);
    /// // Index 32 is scaled, so the centre of 14 bits is the centre of 32.
    /// let high = ControlValue::from_registered(U7::new(32).unwrap(), data);
    /// assert_eq!(high, ControlValue::CENTER);
    /// ```
    #[inline]
    #[must_use]
    pub fn from_registered(index: U7, data: U14) -> Self {
        if scale::is_zero_extended(index) {
            Self(u32::from(data.get()) << 18)
        } else {
            Self::from(data)
        }
    }

    /// The word a change of `delta` makes of this one, as a Relative Controller's two's
    /// complement data does (M2-104 section 7.4.8). The specification says nothing of the
    /// ends of the range, so the sum stays at the end it passes instead of wrapping.
    #[inline]
    #[must_use]
    pub const fn saturating_add_signed(self, delta: i32) -> Self {
        Self(self.0.saturating_add_signed(delta))
    }

    /// Returns `true` if this value means *on* for a switch controller: at or above the
    /// centre, which is 64 or more on a MIDI 1.0 scale (the MIDI 1.0 Detailed Specification
    /// recognizes 0 to 63 as off and 64 to 127 as on; M2-115 section 4.1 keeps that rule when a
    /// MIDI 1.0 value is scaled up). One comparison serves both protocols.
    ///
    /// ```
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::midi1::U7;
    ///
    /// assert!(ControlValue::from(U7::new(64).unwrap()).is_on());
    /// assert!(!ControlValue::from(U7::new(63).unwrap()).is_on());
    /// ```
    #[inline]
    #[must_use]
    pub fn is_on(self) -> bool {
        self >= Self::CENTER
    }

    /// The value as 7 bits: the top 7 bits, the downscale of M2-115 section 3.4
    /// as a plain right shift.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert_eq!(ControlValue::CENTER.to_u7().get(), 64);
    /// assert_eq!(ControlValue::MAX.to_u7().get(), 127);
    /// ```
    #[inline]
    #[must_use]
    pub fn to_u7(self) -> U7 {
        // `>> 25` leaves 7 bits: the mask removes nothing.
        U7::masked((self.0 >> 25) as u8)
    }

    /// The value on the scale of 7 bits, `0.0..=127.0`, where the laws of MIDI 1.0 are given:
    /// the Min-Center-Max scaling of M2-115 section 3 undone without its truncation, so a
    /// 7-bit value that was scaled up reads as itself and a word between two of them reads
    /// between them. Up to the centre a step is `1 << 25`; from the centre to the top, 63
    /// steps.
    ///
    /// ```
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::midi1::U7;
    ///
    /// let steps = ControlValue::from(U7::new(100).unwrap()).to_u7_steps();
    /// assert!((steps - 100.0).abs() < 1e-6);
    /// ```
    #[must_use]
    pub fn to_u7_steps(self) -> f64 {
        let center = f64::from(Self::CENTER.0);
        let word = f64::from(self.0);
        if self.0 <= Self::CENTER.0 {
            word / center * 64.0
        } else {
            64.0 + (word - center) / f64::from(u32::MAX - Self::CENTER.0) * 63.0
        }
    }
}

/// A 7-bit controller or pressure value as the 32-bit word of a MIDI 2.0
/// Control Change or pressure message, scaled Min-Center-Max (M2-115 section
/// 3): 0 stays 0, 64 is [`ControlValue::CENTER`] and 127 is
/// [`ControlValue::MAX`]. [`to_u7`](ControlValue::to_u7) is its right shift
/// back.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::ControlValue;
/// use tutti_ump::midi1::U7;
///
/// assert_eq!(ControlValue::from(U7::new(127).unwrap()), ControlValue::MAX);
/// ```
impl From<U7> for ControlValue {
    #[inline]
    fn from(value: U7) -> Self {
        Self(scale::upscale(u32::from(value.get()), 7, 32))
    }
}

/// The 14-bit data of a MIDI 1.0 Registered or Assignable Controller as the
/// 32-bit word, scaled Min-Center-Max (M2-115 section 3.1).
impl From<U14> for ControlValue {
    #[inline]
    fn from(value: U14) -> Self {
        Self(scale::upscale(u32::from(value.get()), 14, 32))
    }
}

impl From<ControlValue> for u32 {
    #[inline]
    fn from(value: ControlValue) -> Self {
        value.0
    }
}

/// The value as a position on `0..=1`: `get() / 0xFFFF_FFFF`, rounded to the nearest `f64`.
///
/// The map is linear over the whole word, so the centre `0x8000_0000` is just above one half,
/// not exactly `0.5`. Every word comes back unchanged through the conversion the other way.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::{Normalized, RoundFrom};
///
/// assert_eq!(Normalized::round_from(ControlValue::MIN).get(), 0.0);
/// assert_eq!(Normalized::round_from(ControlValue::MAX).get(), 1.0);
/// ```
impl RoundFrom<ControlValue> for Normalized {
    #[inline]
    fn round_from(value: ControlValue) -> Self {
        Normalized::clamped(f64::from(value.0) / f64::from(u32::MAX))
    }
}

/// A position on `0..=1` as the 32-bit word: `round(n * 0xFFFF_FFFF)`, the nearest word, a half
/// rounding away from zero. The result is at most half a step from the exact value.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::{Normalized, RoundFrom};
///
/// assert_eq!(ControlValue::round_from(Normalized::new(1.0).unwrap()), ControlValue::MAX);
/// assert_eq!(ControlValue::round_from(Normalized::new(0.5).unwrap()).get(), 0x8000_0000);
/// ```
impl RoundFrom<Normalized> for ControlValue {
    #[inline]
    fn round_from(value: Normalized) -> Self {
        // On `0..=1`, so the rounded product is on `0..=u32::MAX`.
        Self(libm::round(value.get() * f64::from(u32::MAX)) as u32)
    }
}
