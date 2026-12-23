//! A set of the members of one small numbered range.

use core::{
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
    ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Sub, SubAssign},
};

use crate::{Iter, Slot, bits::Ops};

/// A set of values from a small numbered range, stored as one bit for each possible member: the 16
/// channels or groups, the 32 Function Block numbers, the 128 note numbers, the 256 SysEx 8 Stream
/// IDs, or any other [`Slot`].
///
/// Its methods are like those of std's `BTreeSet`, and members are
/// visited lowest first. `Set` is `Copy` and does not allocate, so most methods take `self` by
/// value.
///
/// # Examples
///
/// ```
/// use tutti_midi_set::{Set, Slot};
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// struct Pad(u8);
///
/// impl Slot for Pad {
///     type Bits = u16;
///     const SLOTS: u16 = 0x00FF;
///     fn position(self) -> u8 {
///         self.0
///     }
///     fn from_position(slot: u8) -> Option<Self> {
///         (slot < 8).then_some(Pad(slot))
///     }
/// }
///
/// let mut pads: Set<Pad> = Set::EMPTY;
/// assert!(pads.insert(Pad(2)));
/// assert!(pads.contains(Pad(2)));
/// assert_eq!(pads.union(Set::ALL).len(), 8);
/// ```
pub struct Set<T: Slot>(T::Bits, PhantomData<fn() -> T>);

impl<T: Slot> Set<T> {
    /// No member.
    pub const EMPTY: Self = Self(<T::Bits as Ops>::EMPTY, PhantomData);
    /// Every member of the range.
    pub const ALL: Self = Self(T::SLOTS, PhantomData);

    /// Creates a set from raw bits, where bit `n` stands for the member in slot `n`. Returns
    /// `None` if a bit is set that is not a slot of the range ([`Slot::SLOTS`]).
    #[must_use]
    pub fn new(bits: T::Bits) -> Option<Self> {
        (bits.and(T::SLOTS) == bits).then_some(Self(bits, PhantomData))
    }

    /// Creates a set from raw bits, ignoring bits that are not slots of the range.
    #[must_use]
    pub fn masked(bits: T::Bits) -> Self {
        Self(bits.and(T::SLOTS), PhantomData)
    }

    /// The bits: bit `n` is the member of slot `n`.
    #[must_use]
    pub const fn bits(self) -> T::Bits {
        self.0
    }

    /// Adds `item` to the set. Returns `true` if the set did not already contain it.
    #[inline]
    pub fn insert(&mut self, item: T) -> bool {
        let was = self.contains(item);
        self.0.set(item.position());
        !was
    }

    /// Removes `item`. Returns `true` if it was in the set.
    #[inline]
    pub fn remove(&mut self, item: T) -> bool {
        let was = self.contains(item);
        self.0.clear(item.position());
        was
    }

    /// Returns `true` if the set contains `item`.
    #[inline]
    #[must_use]
    pub fn contains(self, item: T) -> bool {
        self.0.has(item.position())
    }

    /// Whether there is no member.
    #[inline]
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.0 == <T::Bits as Ops>::EMPTY
    }

    /// How many members there are.
    #[inline]
    #[must_use]
    pub fn len(self) -> usize {
        self.0.count() as usize
    }

    /// Empties the set.
    #[inline]
    pub fn clear(&mut self) {
        self.0 = <T::Bits as Ops>::EMPTY;
    }

    /// The lowest member.
    #[inline]
    #[must_use]
    pub fn first(self) -> Option<T> {
        self.0.lowest().and_then(T::from_position)
    }

    /// The highest member.
    #[inline]
    #[must_use]
    pub fn last(self) -> Option<T> {
        self.0.highest().and_then(T::from_position)
    }

    /// Returns an iterator over the members, lowest first.
    #[inline]
    #[must_use]
    pub fn iter(self) -> Iter<T> {
        Iter::new(self.0)
    }

    /// The members at or above `from`, lowest first.
    #[inline]
    #[must_use]
    pub fn iter_from(self, from: T) -> Iter<T> {
        Iter::new(self.0.at_or_above(from.position()))
    }

    /// The members of either set.
    #[inline]
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        Self(self.0.or(other.0), PhantomData)
    }

    /// The members of both sets.
    #[inline]
    #[must_use]
    pub fn intersection(self, other: Self) -> Self {
        Self(self.0.and(other.0), PhantomData)
    }

    /// The members of this set that `other` lacks.
    #[inline]
    #[must_use]
    pub fn difference(self, other: Self) -> Self {
        Self(self.0.and_not(other.0), PhantomData)
    }

    /// Returns `true` if every member of `self` is also in `other`.
    #[inline]
    #[must_use]
    pub fn is_subset(self, other: Self) -> bool {
        self.difference(other).is_empty()
    }

    /// Returns `true` if every member of `other` is also in `self`.
    #[inline]
    #[must_use]
    pub fn is_superset(self, other: Self) -> bool {
        other.is_subset(self)
    }

    /// Returns `true` if the two sets have no member in common.
    #[inline]
    #[must_use]
    pub fn is_disjoint(self, other: Self) -> bool {
        self.intersection(other).is_empty()
    }
}

impl<T: Slot<Bits = u16>> Set<T> {
    /// [`new`](Set::new) in a `const`, for a range of at most 16 slots, such as the MIDI
    /// channels or groups.
    ///
    /// ```
    /// use tutti_midi_set::{Set, Slot};
    ///
    /// # #[derive(Clone, Copy)]
    /// # struct Pad(u8);
    /// # impl Slot for Pad {
    /// #     type Bits = u16;
    /// #     const SLOTS: u16 = 0x00FF;
    /// #     fn position(self) -> u8 {
    /// #         self.0
    /// #     }
    /// #     fn from_position(slot: u8) -> Option<Self> {
    /// #         (slot < 8).then_some(Pad(slot))
    /// #     }
    /// # }
    /// const SECOND_AND_THIRD: Set<Pad> = Set::from_bits(0b0110).unwrap();
    /// assert_eq!(SECOND_AND_THIRD.len(), 2);
    /// ```
    #[must_use]
    pub const fn from_bits(bits: u16) -> Option<Self> {
        if bits & T::SLOTS == bits {
            Some(Self(bits, PhantomData))
        } else {
            None
        }
    }
}

impl<T: Slot> BitOr for Set<T> {
    type Output = Self;

    /// [`union`](Set::union).
    fn bitor(self, other: Self) -> Self {
        self.union(other)
    }
}

impl<T: Slot> BitOrAssign for Set<T> {
    fn bitor_assign(&mut self, other: Self) {
        *self = self.union(other);
    }
}

impl<T: Slot> BitAnd for Set<T> {
    type Output = Self;

    /// [`intersection`](Set::intersection).
    fn bitand(self, other: Self) -> Self {
        self.intersection(other)
    }
}

impl<T: Slot> BitAndAssign for Set<T> {
    fn bitand_assign(&mut self, other: Self) {
        *self = self.intersection(other);
    }
}

impl<T: Slot> Sub for Set<T> {
    type Output = Self;

    /// [`difference`](Set::difference).
    fn sub(self, other: Self) -> Self {
        self.difference(other)
    }
}

impl<T: Slot> SubAssign for Set<T> {
    fn sub_assign(&mut self, other: Self) {
        *self = self.difference(other);
    }
}

impl<T: Slot> IntoIterator for &Set<T> {
    type Item = T;
    type IntoIter = Iter<T>;

    fn into_iter(self) -> Iter<T> {
        self.iter()
    }
}

impl<T: Slot> IntoIterator for Set<T> {
    type Item = T;
    type IntoIter = Iter<T>;

    fn into_iter(self) -> Iter<T> {
        self.iter()
    }
}

impl<T: Slot> FromIterator<T> for Set<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        let mut set = Self::EMPTY;
        set.extend(items);
        set
    }
}

impl<T: Slot, const N: usize> From<[T; N]> for Set<T> {
    fn from(items: [T; N]) -> Self {
        items.into_iter().collect()
    }
}

impl<T: Slot> Extend<T> for Set<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        for item in items {
            self.insert(item);
        }
    }
}

impl<T: Slot> Clone for Set<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Slot> Copy for Set<T> {}

impl<T: Slot> Default for Set<T> {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl<T: Slot> PartialEq for Set<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T: Slot> Eq for Set<T> {}

impl<T: Slot> Hash for Set<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

impl<T: Slot + fmt::Debug> fmt::Debug for Set<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// Serializes the set as its raw bits.
#[cfg(feature = "serde")]
impl<T: Slot> serde::Serialize for Set<T>
where
    T::Bits: serde::Serialize,
{
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// Deserializes raw bits; returns an error if a bit is set for a position that has no member.
#[cfg(feature = "serde")]
impl<'de, T: Slot> serde::Deserialize<'de> for Set<T>
where
    T::Bits: serde::Deserialize<'de>,
{
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(T::Bits::deserialize(deserializer)?)
            .ok_or_else(|| serde::de::Error::custom("a bit of the set is past its range"))
    }
}
