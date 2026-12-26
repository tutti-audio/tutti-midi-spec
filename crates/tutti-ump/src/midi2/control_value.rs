//! The 32-bit value of a knob, pedal or pressure message.

use tutti_units::{Bipolar, Normalized, RoundFrom};

use crate::midi2::BendValue;
use crate::scale;
use tutti_midi1::{U7, U14};

/// The position of a knob, pedal or key pressure, as a 32-bit number.
///
/// Control Change, Channel and Key Pressure, Registered and Assignable Controllers and Per-Note
/// Controllers all carry one (M2-104 section 7.4).
///
/// It is not a MIDI 1.0 value: a raw 127 here is nearly zero. Every `u32` is a value, so no
/// constructor can fail.
///
/// # Examples
///
/// A volume knob halfway up:
///
/// ```
/// use tutti_ump::midi1::control_change::ControllerNumber;
/// use tutti_ump::midi2::{ChannelVoice, ControlValue};
///
/// let half = ControlValue::new(0x8000_0000);
/// let volume = ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, half);
/// assert!(matches!(volume, ChannelVoice::ControlChange { value, .. } if value == ControlValue::CENTER));
/// // On the MIDI 1.0 scale of 0 to 127 this is 64.
/// assert_eq!(half.to_u7().get(), 64);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct ControlValue(u32);

impl ControlValue {
    /// The lowest value, 0.
    pub const MIN: Self = Self(0);

    /// The middle, `0x8000_0000`, which is what a MIDI 1.0 value of 64 scales up to.
    pub const CENTER: Self = Self(0x8000_0000);

    /// The highest value, `0xFFFF_FFFF`.
    pub const MAX: Self = Self(u32::MAX);

    /// Creates the value with the 32 bits `raw`.
    ///
    /// See the example on [`ControlValue`].
    #[inline]
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// Returns the 32 bits.
    ///
    /// See the example on [`ControlValue`].
    #[inline]
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// Returns the value of a 7-bit MIDI 1.0 setting, scaled as `From<U7>` scales it, in a
    /// `const`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// const FULL: ControlValue = ControlValue::from_u7(U7::MAX);
    /// assert_eq!(FULL, ControlValue::MAX);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_u7(value: U7) -> Self {
        Self(scale::upscale(value.get() as u32, 7, 32))
    }

    /// Returns the value of a 14-bit MIDI 1.0 setting, scaled as `From<U14>` scales it, in a
    /// `const`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U14;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// const FULL: ControlValue = ControlValue::from_u14(U14::MAX);
    /// assert_eq!(FULL, ControlValue::MAX);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_u14(value: U14) -> Self {
        Self(scale::upscale(value.get() as u32, 14, 32))
    }
}

impl ControlValue {
    /// Converts the 14-bit data of a standard setting (Registered Controller `index`) to 32 bits.
    ///
    /// For an index of 0 to 31, in every bank, the 14 bits go to the top of the word unchanged.
    /// Those settings are fixed-point numbers. The others are scaled Min-Center-Max (M2-115 section
    /// 4.1).
    ///
    /// # Examples
    ///
    /// The same data, for two indexes:
    ///
    /// ```
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::midi1::{U7, U14};
    ///
    /// let data = U14::new(0x2000).unwrap();
    /// let low = ControlValue::from_registered(U7::new(1).unwrap(), data);
    /// assert_eq!(low.get(), 0x2000 << 18);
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

    /// Returns this value changed by `delta`, stopping at the ends of the range.
    ///
    /// This is what a Relative Controller message does (M2-104 section 7.4.8). The specification
    /// says nothing about the ends, so this stops there instead of wrapping around.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert_eq!(ControlValue::new(10).saturating_add_signed(-3).get(), 7);
    /// assert_eq!(ControlValue::new(10).saturating_add_signed(-30), ControlValue::MIN);
    /// assert_eq!(ControlValue::MAX.saturating_add_signed(1), ControlValue::MAX);
    /// ```
    #[inline]
    #[must_use]
    pub const fn saturating_add_signed(self, delta: i32) -> Self {
        Self(self.0.saturating_add_signed(delta))
    }

    /// Returns `true` if a switch, such as a pedal, is on.
    ///
    /// On means at or above the middle, which is 64 or more on the MIDI 1.0 scale. The MIDI 1.0
    /// Detailed Specification reads 0 to 63 as off and 64 to 127 as on. M2-115 section 4.1 keeps
    /// that rule when a value is scaled up.
    ///
    /// # Examples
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

    /// Returns the value on the MIDI 1.0 scale of 0 to 127: the top 7 bits (M2-115 section 3.4).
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

    /// Returns the value on the MIDI 1.0 scale, `0.0..=127.0`, with the fraction kept.
    ///
    /// Use it for a formula written for MIDI 1.0 numbers. A 7-bit value that was scaled up reads as
    /// itself, and a value between two of them reads between them.
    ///
    /// It undoes the Min-Center-Max scaling of M2-115 section 3 without truncating. Up to the
    /// middle one step is `1 << 25`; from the middle to the top there are 63 steps.
    ///
    /// # Examples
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

/// Scales a MIDI 1.0 value (0 to 127) up to 32 bits (M2-115 section 3).
///
/// 0 stays 0, 64 is [`ControlValue::CENTER`] and 127 is [`ControlValue::MAX`].
/// [`to_u7`](ControlValue::to_u7) goes back.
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

/// Scales the 14-bit data of a MIDI 1.0 setting up to 32 bits, Min-Center-Max (M2-115 section
/// 3.1).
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

/// Converts the value to a number from 0.0 to 1.0: `get() / 0xFFFF_FFFF`, rounded to the
/// nearest `f64`.
///
/// ```
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::{Normalized, RoundFrom};
///
/// assert_eq!(Normalized::round_from(ControlValue::MIN).get(), 0.0);
/// assert_eq!(Normalized::round_from(ControlValue::MAX).get(), 1.0);
/// ```
///
/// The map is linear, so the middle `0x8000_0000` is just above one half. Every value comes back
/// unchanged through the reverse conversion.
impl RoundFrom<ControlValue> for Normalized {
    #[inline]
    fn round_from(value: ControlValue) -> Self {
        Normalized::clamped(f64::from(value.0) / f64::from(u32::MAX))
    }
}

/// Converts a number from 0.0 to 1.0 to 32 bits: the nearest of `n * 0xFFFF_FFFF`.
///
/// A half rounds away from zero, so the result is at most half a step from the exact value.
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

/// Converts a value that has a middle, such as pan, to a number from -1.0 to +1.0.
///
/// The middle `0x8000_0000` is exactly 0, the two ends exactly -1 and +1, and each side is linear
/// on its own, as for a [`BendValue`]. Use [`Normalized`] for a value that starts at zero, such
/// as a volume.
///
/// ```
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::{Bipolar, RoundFrom};
///
/// assert_eq!(Bipolar::round_from(ControlValue::CENTER).get(), 0.0);
/// assert_eq!(Bipolar::round_from(ControlValue::MAX).get(), 1.0);
/// ```
impl RoundFrom<ControlValue> for Bipolar {
    #[inline]
    fn round_from(value: ControlValue) -> Self {
        Bipolar::round_from(BendValue::new(value.0))
    }
}

/// Converts a number from -1.0 to +1.0 to a value with a middle: the reverse of the conversion
/// to [`Bipolar`].
///
/// ```
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::{Bipolar, RoundFrom};
///
/// assert_eq!(ControlValue::round_from(Bipolar::NEUTRAL), ControlValue::CENTER);
/// assert_eq!(ControlValue::round_from(Bipolar::MIN), ControlValue::MIN);
/// ```
impl RoundFrom<Bipolar> for ControlValue {
    #[inline]
    fn round_from(value: Bipolar) -> Self {
        Self(BendValue::round_from(value).get())
    }
}
