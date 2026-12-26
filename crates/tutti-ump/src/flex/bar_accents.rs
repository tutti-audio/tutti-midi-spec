//! The Bar Accent fields of Set Metronome (M2-104 section 7.5.5).

use core::num::NonZeroU8;

/// How a bar divides into groups of beats, each group starting with an accent.
///
/// The parts are the beats of each group and add up to the beats in the bar. 5/4 may be felt as
/// 3 + 2. The variants allow only the shapes the specification does, so a part never follows a
/// missing one.
///
/// The Bar Accent fields of Set Metronome, M2-104 section 7.5.5.
///
/// # Examples
///
/// ```
/// use core::num::NonZeroU8;
/// use tutti_ump::flex::BarAccents;
///
/// let part = |n| NonZeroU8::new(n).unwrap();
/// let five = BarAccents::Two(part(3), part(2));
/// assert_eq!((five.beats(), five.parts()), (5, [3, 2, 0]));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BarAccents {
    /// One group: the number is the bar's beat count.
    Undivided(NonZeroU8),
    /// Two groups, such as 3 + 2.
    Two(NonZeroU8, NonZeroU8),
    /// Three groups, such as 4 + 4 + 1.
    Three(NonZeroU8, NonZeroU8, NonZeroU8),
    /// A shape the specification does not have, as read from a packet: a first part of zero, or a
    /// part after a zero one.
    Reserved(ReservedAccents),
}

impl BarAccents {
    /// Returns the beats in the bar: the sum of the parts.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroU8;
    /// use tutti_ump::flex::BarAccents;
    ///
    /// let part = |n| NonZeroU8::new(n).unwrap();
    /// assert_eq!(BarAccents::Three(part(4), part(4), part(1)).beats(), 9);
    /// ```
    #[must_use]
    pub const fn beats(self) -> u16 {
        let [a, b, c] = self.parts();
        a as u16 + b as u16 + c as u16
    }

    /// Returns the three parts as the packet carries them, with zero for a missing part.
    ///
    /// # Examples
    ///
    /// See the example on [`BarAccents`].
    #[must_use]
    pub const fn parts(self) -> [u8; 3] {
        match self {
            Self::Undivided(a) => [a.get(), 0, 0],
            Self::Two(a, b) => [a.get(), b.get(), 0],
            Self::Three(a, b, c) => [a.get(), b.get(), c.get()],
            Self::Reserved(r) => r.parts(),
        }
    }

    /// Returns the accents of three parts.
    ///
    /// Returns `None` for a shape the specification does not have: a first part of zero, or a part
    /// after a zero one.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::flex::BarAccents;
    ///
    /// assert_eq!(BarAccents::from_parts([3, 3, 0]).map(BarAccents::beats), Some(6));
    /// assert_eq!(BarAccents::from_parts([3, 0, 3]), None);
    /// ```
    #[must_use]
    pub const fn from_parts(parts: [u8; 3]) -> Option<Self> {
        match (
            NonZeroU8::new(parts[0]),
            NonZeroU8::new(parts[1]),
            NonZeroU8::new(parts[2]),
        ) {
            (Some(a), None, None) => Some(Self::Undivided(a)),
            (Some(a), Some(b), None) => Some(Self::Two(a, b)),
            (Some(a), Some(b), Some(c)) => Some(Self::Three(a, b, c)),
            _ => None,
        }
    }

    /// The accents of the three fields as the wire carried them: a shape
    /// section 7.5.5 does not have is kept as [`Reserved`](Self::Reserved).
    pub(crate) const fn from_wire(parts: [u8; 3]) -> Self {
        match Self::from_parts(parts) {
            Some(accents) => accents,
            None => Self::Reserved(ReservedAccents::from_wire(parts)),
        }
    }
}

/// Bar accents of a shape the specification does not have, kept as read.
///
/// You cannot create one: decoding a packet does, and so does deserializing. The rest of the
/// message stays readable and writes back unchanged.
///
/// M2-104 section 7.5.5.
///
/// ```compile_fail,E0423
/// use tutti_ump::flex::ReservedAccents;
/// let _ = ReservedAccents([3, 0, 2]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "[u8; 3]", into = "[u8; 3]"))]
pub struct ReservedAccents([u8; 3]);

/// The error for deserializing [`ReservedAccents`] from parts that are a shape the
/// specification does have (M2-104 section 7.5.5).
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("accents {0:?} are a shape section 7.5.5 has, not a reserved one")]
pub struct DefinedAccentsError(pub [u8; 3]);

// The serde form is the three parts, read back only for a shape section 7.5.5 does
// not have.
#[cfg(feature = "serde")]
impl TryFrom<[u8; 3]> for ReservedAccents {
    type Error = DefinedAccentsError;

    fn try_from(parts: [u8; 3]) -> Result<Self, Self::Error> {
        match BarAccents::from_parts(parts) {
            None => Ok(Self(parts)),
            Some(_) => Err(DefinedAccentsError(parts)),
        }
    }
}

#[cfg(feature = "serde")]
impl From<ReservedAccents> for [u8; 3] {
    fn from(accents: ReservedAccents) -> Self {
        accents.0
    }
}

impl ReservedAccents {
    pub(crate) const fn from_wire(parts: [u8; 3]) -> Self {
        Self(parts)
    }

    /// Returns the three parts as the packet carried them.
    ///
    /// See the example on [`BarAccents`].
    #[must_use]
    pub const fn parts(self) -> [u8; 3] {
        self.0
    }
}
