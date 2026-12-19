//! The velocity field of a MIDI 2.0 Note On or Note Off.

use crate::scale;
use tutti_midi1::{U7, U14};
use tutti_units::RoundFrom;

/// The 16-bit velocity of a MIDI 2.0 Note On or Note Off (M2-104 section 7.4.2).
///
/// This is the wire's 16-bit field, `0` to `0xFFFF`, and not a MIDI 1.0
/// velocity: `Velocity::new(100)` is a velocity of 100 out of 65535, which
/// is nearly silent, and a MIDI 1.0 velocity of 100 is `51492` here. Every
/// `u16` is a velocity, so there is no refusing constructor. Zero is a Note On
/// here, not a Note Off.
///
/// # Examples
///
/// ```
/// use tutti_ump::{Message, Ump};
/// use tutti_ump::midi1::MidiChannel;
/// use tutti_ump::midi2::Velocity;
/// use tutti_ump::midi1::channel_voice::NoteNumber;
///
/// // Half of the 16-bit range, which is a MIDI 1.0 velocity of 64.
/// let on = Message::Midi2ChannelVoice(
///     MidiChannel::MIN.into(),
///     tutti_ump::midi2::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000)),
/// );
/// assert_eq!(Ump::from(on).words()[1] >> 16, 0x8000);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Velocity(u16);

impl Velocity {
    /// Velocity 0.
    pub const MIN: Self = Self(0);

    /// Velocity `0x8000`, the midpoint of the range: M2-115 section 3 upscales a
    /// MIDI 1.0 velocity of 64 to it.
    pub const CENTER: Self = Self(0x8000);

    /// Velocity `0xFFFF`.
    pub const MAX: Self = Self(u16::MAX);

    /// The velocity whose field is `raw`.
    #[inline]
    #[must_use]
    pub const fn new(raw: u16) -> Self {
        Self(raw)
    }

    /// The field's 16 bits.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl Velocity {
    /// The velocity as 7 bits: the top 7 bits, the downscale of M2-115 section
    /// 3.4 as a plain right shift.
    ///
    /// A nonzero velocity below `0x0200` is 0, which MIDI 1.0 reads as a Note
    /// Off. A Note On goes through [`to_note_on_u7`](Self::to_note_on_u7)
    /// instead.
    #[inline]
    #[must_use]
    pub fn to_u7(self) -> U7 {
        // `>> 9` leaves 7 bits: the mask removes nothing.
        U7::masked((self.0 >> 9) as u8)
    }

    /// The velocity as 7 bits, never 0: a MIDI 1.0 Note On with velocity 0 is a
    /// Note Off, so a nonzero velocity below `0x0200` is 1, the lowest audible
    /// Note On velocity.
    #[inline]
    #[must_use]
    pub fn to_note_on_u7(self) -> U7 {
        self.to_u7().max(U7::masked(1))
    }
}

/// A 7-bit velocity as the 16-bit field of a Note On or Note Off, scaled
/// Min-Center-Max (M2-115 section 3.4): 0 stays 0, 64 is `0x8000` and 127 is
/// `0xFFFF`. [`to_u7`](Velocity::to_u7) is its right shift back.
///
/// This is the named way from a MIDI 1.0 velocity to a MIDI 2.0 one:
/// `Velocity::new(100)` is a velocity of 100 out of 65535, not a MIDI 1.0
/// 100.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::Velocity;
/// use tutti_ump::midi1::U7;
///
/// assert_eq!(Velocity::from(U7::new(100).unwrap()).get(), 51492);
/// ```
impl From<U7> for Velocity {
    #[inline]
    fn from(velocity: U7) -> Self {
        Self(scale::upscale(u32::from(velocity.get()), 7, 16) as u16)
    }
}

/// A 14-bit velocity (a MIDI 1.0 High Resolution Velocity Prefix and velocity)
/// as the 16-bit field, scaled Min-Center-Max.
impl From<U14> for Velocity {
    #[inline]
    fn from(velocity: U14) -> Self {
        Self(scale::upscale(u32::from(velocity.get()), 14, 16) as u16)
    }
}

impl From<Velocity> for u16 {
    #[inline]
    fn from(velocity: Velocity) -> Self {
        velocity.0
    }
}

/// The velocity as a [`tutti_units::Velocity`] on `0..=1`: `get() / 0xFFFF`, rounded to the
/// nearest `f64`.
///
/// The map is linear over the whole field, so [`CENTER`](Velocity::CENTER) (`0x8000`) is just
/// above one half, not exactly `0.5`. Every field value comes back unchanged through the
/// conversion the other way.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::Velocity;
/// use tutti_units::{RoundFrom, Velocity as UnitVelocity};
///
/// assert_eq!(UnitVelocity::round_from(Velocity::MIN), UnitVelocity::SILENT);
/// assert_eq!(UnitVelocity::round_from(Velocity::MAX), UnitVelocity::MAX);
/// ```
impl RoundFrom<Velocity> for tutti_units::Velocity {
    #[inline]
    fn round_from(velocity: Velocity) -> Self {
        tutti_units::Velocity::clamped(f64::from(velocity.0) / f64::from(u16::MAX))
    }
}

/// A velocity on `0..=1` as the 16-bit field: `round(v * 0xFFFF)`, the nearest of the field's
/// 65536 steps, a half up rounding away from zero. The result is at most half a step,
/// `1 / (2 * 0xFFFF)`, from the exact value.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::Velocity;
/// use tutti_units::{RoundFrom, Velocity as UnitVelocity};
///
/// assert_eq!(Velocity::round_from(UnitVelocity::MAX), Velocity::MAX);
/// // 0.5 is 32767.5 steps, which rounds up to the wire's centre.
/// assert_eq!(Velocity::round_from(UnitVelocity::new(0.5).unwrap()), Velocity::CENTER);
/// ```
impl RoundFrom<tutti_units::Velocity> for Velocity {
    #[inline]
    fn round_from(velocity: tutti_units::Velocity) -> Self {
        // On `0..=1`, so the product is on `0..=65535` and fits the field.
        Self(libm::round(velocity.get() * f64::from(u16::MAX)) as u16)
    }
}
