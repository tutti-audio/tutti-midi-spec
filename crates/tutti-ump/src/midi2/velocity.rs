//! How hard a key is struck or released.

use crate::scale;
use tutti_midi1::{U7, U14};
use tutti_units::RoundFrom;

/// How hard a key is struck, or how fast it is released, as a 16-bit number.
///
/// It runs from 0 to 65535 (M2-104 section 7.4.2). MIDI 1.0 used 0 to 127, so
/// `Velocity::new(100)` is nearly silent here. A MIDI 1.0 velocity of 100 is `51492`.
///
/// A zero is a Note On here, not a Note Off. Every `u16` is a velocity, so no constructor can
/// fail.
///
/// # Examples
///
/// A medium-strength press, which is 64 on the MIDI 1.0 scale:
///
/// ```
/// use tutti_ump::midi2::Velocity;
/// use tutti_ump::midi1::U7;
///
/// let medium = Velocity::new(0x8000);
/// assert_eq!(medium.to_u7().get(), 64);
/// assert_eq!(Velocity::from(U7::new(64).unwrap()), medium);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Velocity(u16);

impl Velocity {
    /// Velocity 0.
    pub const MIN: Self = Self(0);

    /// The middle, `0x8000`, which is what a MIDI 1.0 velocity of 64 scales up to (M2-115 section
    /// 3).
    pub const CENTER: Self = Self(0x8000);

    /// The release velocity of a note whose release nobody measured, `0x8000`.
    ///
    /// It is [`DEFAULT_RELEASE_VELOCITY`](tutti_midi1::channel_voice::DEFAULT_RELEASE_VELOCITY)
    /// scaled up, which is what a MIDI 1.0 Note On of velocity 0 becomes (M2-104 Appendix
    /// D.3.1). Give it to a note you end for an All Notes Off, a mode message or a stop. See
    /// [`Message::default_note_off`](crate::Message::default_note_off).
    ///
    /// For a unit velocity, `tutti_units::Velocity::round_from(Velocity::DEFAULT_RELEASE)`.
    pub const DEFAULT_RELEASE: Self = Self::CENTER;

    /// The hardest strike, `0xFFFF`.
    pub const MAX: Self = Self(u16::MAX);

    /// Creates the velocity with the 16 bits `raw`.
    ///
    /// See the example on [`Velocity`].
    #[inline]
    #[must_use]
    pub const fn new(raw: u16) -> Self {
        Self(raw)
    }

    /// Returns the 16 bits.
    ///
    /// See the example on [`Velocity`].
    #[inline]
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl Velocity {
    /// Returns the velocity on the MIDI 1.0 scale: the top 7 bits (M2-115 section 3.4).
    ///
    /// A small non-zero velocity, below `0x0200`, becomes 0. MIDI 1.0 reads a Note On of 0 as a
    /// Note Off, so use [`to_note_on_u7`](Self::to_note_on_u7) for a Note On.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::Velocity;
    ///
    /// let faint = Velocity::new(1);
    /// assert_eq!(faint.to_u7().get(), 0);
    /// assert_eq!(faint.to_note_on_u7().get(), 1);
    /// ```
    #[inline]
    #[must_use]
    pub fn to_u7(self) -> U7 {
        // `>> 9` leaves 7 bits: the mask removes nothing.
        U7::masked((self.0 >> 9) as u8)
    }

    /// Returns the velocity on the MIDI 1.0 scale, never 0.
    ///
    /// A MIDI 1.0 Note On with velocity 0 means Note Off. So the result is at least 1. See
    /// [`to_u7`](Self::to_u7) for an example.
    #[inline]
    #[must_use]
    pub fn to_note_on_u7(self) -> U7 {
        self.to_u7().max(U7::masked(1))
    }
}

/// Scales a MIDI 1.0 velocity (0 to 127) up to 16 bits (M2-115 section 3.4).
///
/// 0 stays 0, 64 is `0x8000` and 127 is `0xFFFF`. This is how to turn a MIDI 1.0 velocity into
/// a MIDI 2.0 one.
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

/// Scales a 14-bit velocity to 16 bits, Min-Center-Max.
///
/// A MIDI 1.0 High Resolution Velocity Prefix and a velocity together make 14 bits.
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

/// Converts to a number from 0.0 to 1.0: `get() / 0xFFFF`, rounded to the nearest `f64`.
///
/// ```
/// use tutti_ump::midi2::Velocity;
/// use tutti_units::{RoundFrom, Velocity as UnitVelocity};
///
/// assert_eq!(UnitVelocity::round_from(Velocity::MIN), UnitVelocity::SILENT);
/// assert_eq!(UnitVelocity::round_from(Velocity::MAX), UnitVelocity::MAX);
/// ```
///
/// The map is linear, so [`CENTER`](Velocity::CENTER) is just above one half. Every value comes
/// back unchanged through the reverse conversion.
impl RoundFrom<Velocity> for tutti_units::Velocity {
    #[inline]
    fn round_from(velocity: Velocity) -> Self {
        tutti_units::Velocity::clamped(f64::from(velocity.0) / f64::from(u16::MAX))
    }
}

/// Converts a number from 0.0 to 1.0 to 16 bits: the nearest of the 65536 steps.
///
/// A half rounds up, so the result is at most `1 / (2 * 0xFFFF)` from the exact value.
///
/// ```
/// use tutti_ump::midi2::Velocity;
/// use tutti_units::{RoundFrom, Velocity as UnitVelocity};
///
/// assert_eq!(Velocity::round_from(UnitVelocity::MAX), Velocity::MAX);
/// // 0.5 is 32767.5 steps, which rounds up to the middle.
/// assert_eq!(Velocity::round_from(UnitVelocity::new(0.5).unwrap()), Velocity::CENTER);
/// ```
impl RoundFrom<tutti_units::Velocity> for Velocity {
    #[inline]
    fn round_from(velocity: tutti_units::Velocity) -> Self {
        // On `0..=1`, so the product is on `0..=65535` and fits the field.
        Self(libm::round(velocity.get() * f64::from(u16::MAX)) as u16)
    }
}
