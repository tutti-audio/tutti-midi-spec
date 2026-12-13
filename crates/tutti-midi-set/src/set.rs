//! A set of the members of one small numbered range.

use core::{
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
    ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Sub, SubAssign},
};

use crate::{Iter, Slot, bits::Ops};

/// A set of the members of one small range, one bit each: the sixteen
/// [`MidiChannel`](tutti_midi1::MidiChannel)s or [`MidiGroup`](tutti_ump::MidiGroup)s, the
/// thirty-two [`function_block::Id`](tutti_ump::function_block::Id)s, the 128 [`NoteNumber`](tutti_midi1::channel_voice::NoteNumber)s, the 256
/// [`sysex8::StreamId`](tutti_ump::sysex8::StreamId)s, or any [`Slot`].
///
/// It reads as `BTreeSet`: [`insert`](Self::insert) and [`remove`](Self::remove) answer what
/// std's do, [`iter`](Self::iter) walks the members lowest first, and the set collects, extends,
/// compares, hashes and (with `T: Debug`) prints as the members. It is `Copy` and holds no
/// allocation, so its methods take `self`.
pub struct Set<T: Slot>(T::Bits, PhantomData<fn() -> T>);

impl<T: Slot> Set<T> {
    /// No member.
    pub const EMPTY: Self = Self(<T::Bits as Ops>::EMPTY, PhantomData);
    /// Every member of the range.
    pub const ALL: Self = Self(T::SLOTS, PhantomData);

    /// The set whose bit `n` is the member of slot `n`, or `None` when a bit is no slot of the
    /// range ([`Slot::SLOTS`]); a range that fills its word has none.
    #[must_use]
    pub fn new(bits: T::Bits) -> Option<Self> {
        (bits.and(T::SLOTS) == bits).then_some(Self(bits, PhantomData))
    }

    /// The set of the bits of `bits` that are slots of the range; the others are dropped. For
    /// the bits a decoder has just framed from a field wider than the range.
    #[must_use]
    pub fn masked(bits: T::Bits) -> Self {
        Self(bits.and(T::SLOTS), PhantomData)
    }

    /// The bits: bit `n` is the member of slot `n`.
    #[must_use]
    pub const fn bits(self) -> T::Bits {
        self.0
    }

    /// Adds `item`; whether it was not a member before.
    #[inline]
    pub fn insert(&mut self, item: T) -> bool {
        let was = self.contains(item);
        self.0.set(item.slot());
        !was
    }

    /// Removes `item`; whether it was a member.
    #[inline]
    pub fn remove(&mut self, item: T) -> bool {
        let was = self.contains(item);
        self.0.clear(item.slot());
        was
    }

    /// Whether `item` is a member.
    #[inline]
    #[must_use]
    pub fn contains(self, item: T) -> bool {
        self.0.has(item.slot())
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
        self.0.lowest().and_then(T::from_slot)
    }

    /// The highest member.
    #[inline]
    #[must_use]
    pub fn last(self) -> Option<T> {
        self.0.highest().and_then(T::from_slot)
    }

    /// The members, lowest first.
    #[inline]
    #[must_use]
    pub fn iter(self) -> Iter<T> {
        Iter::new(self.0)
    }

    /// The members at or above `from`, lowest first.
    #[inline]
    #[must_use]
    pub fn iter_from(self, from: T) -> Iter<T> {
        Iter::new(self.0.at_or_above(from.slot()))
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

    /// Whether every member of this set is a member of `other`.
    #[inline]
    #[must_use]
    pub fn is_subset(self, other: Self) -> bool {
        self.difference(other).is_empty()
    }

    /// Whether every member of `other` is a member of this set.
    #[inline]
    #[must_use]
    pub fn is_superset(self, other: Self) -> bool {
        other.is_subset(self)
    }

    /// Whether the two sets share no member.
    #[inline]
    #[must_use]
    pub fn is_disjoint(self, other: Self) -> bool {
        self.intersection(other).is_empty()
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

/// A set is its bits.
#[cfg(feature = "serde")]
impl<T: Slot> serde::Serialize for Set<T>
where
    T::Bits: serde::Serialize,
{
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// Bits past the range are refused, not dropped.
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
