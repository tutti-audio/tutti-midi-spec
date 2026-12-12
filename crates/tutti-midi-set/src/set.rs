//! A set of the members of one small numbered range.

use core::{
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
    ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Sub, SubAssign},
};

use tutti_ump::stream::{FunctionBlockCount, FunctionBlockId};

use crate::{MidiSetIter, MidiSlot, word::Word};

/// A set of the members of one small range, one bit each: the sixteen
/// [`MidiChannel`](tutti_ump::MidiChannel)s or [`MidiGroup`](tutti_ump::MidiGroup)s, the
/// thirty-two [`FunctionBlockId`]s, the 128 [`NoteNumber`](tutti_ump::NoteNumber)s, the 256
/// [`Sysex8StreamId`](tutti_ump::sysex::Sysex8StreamId)s, or any [`MidiSlot`].
///
/// It reads as `BTreeSet`: [`insert`](Self::insert) and [`remove`](Self::remove) answer what
/// std's do, [`iter`](Self::iter) walks the members lowest first, and the set collects, extends,
/// compares, hashes and (with `T: Debug`) prints as the members. It is `Copy` and holds no
/// allocation, so its methods take `self`.
pub struct MidiSet<T: MidiSlot>(T::Word, PhantomData<fn() -> T>);

impl<T: MidiSlot> MidiSet<T> {
    /// No member.
    pub const EMPTY: Self = Self(<T::Word as Word>::EMPTY, PhantomData);
    /// Every member of the range.
    pub const ALL: Self = Self(T::SLOTS, PhantomData);

    /// The set whose bit `n` is the member of slot `n`. A bit that is no slot of the range
    /// ([`MidiSlot::SLOTS`]) is dropped; a range that fills its word has none.
    #[must_use]
    pub fn from_bits(bits: T::Word) -> Self {
        Self(bits.and(T::SLOTS), PhantomData)
    }

    /// The bits: bit `n` is the member of slot `n`.
    #[must_use]
    pub const fn bits(self) -> T::Word {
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
        self.0 == <T::Word as Word>::EMPTY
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
        self.0 = <T::Word as Word>::EMPTY;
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
    pub fn iter(self) -> MidiSetIter<T> {
        MidiSetIter::new(self.0)
    }

    /// The members at or above `from`, lowest first: a walk that may remove what it has
    /// passed.
    #[inline]
    pub fn iter_from(self, from: T) -> MidiSetIter<T> {
        MidiSetIter::new(self.0.at_or_above(from.slot()))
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

impl MidiSet<FunctionBlockId> {
    /// Whether every block numbered below `count` is a member. An Endpoint that
    /// declares `count` blocks numbers them from 0, so this answers whether all of
    /// them are in the set.
    #[must_use]
    pub fn covers(self, count: FunctionBlockCount) -> bool {
        let below = <u32 as Word>::below(u32::from(count.get()));
        self.0.and(below) == below
    }
}

impl<T: MidiSlot> BitOr for MidiSet<T> {
    type Output = Self;

    /// [`union`](MidiSet::union).
    fn bitor(self, other: Self) -> Self {
        self.union(other)
    }
}

impl<T: MidiSlot> BitOrAssign for MidiSet<T> {
    fn bitor_assign(&mut self, other: Self) {
        *self = self.union(other);
    }
}

impl<T: MidiSlot> BitAnd for MidiSet<T> {
    type Output = Self;

    /// [`intersection`](MidiSet::intersection).
    fn bitand(self, other: Self) -> Self {
        self.intersection(other)
    }
}

impl<T: MidiSlot> BitAndAssign for MidiSet<T> {
    fn bitand_assign(&mut self, other: Self) {
        *self = self.intersection(other);
    }
}

impl<T: MidiSlot> Sub for MidiSet<T> {
    type Output = Self;

    /// [`difference`](MidiSet::difference).
    fn sub(self, other: Self) -> Self {
        self.difference(other)
    }
}

impl<T: MidiSlot> SubAssign for MidiSet<T> {
    fn sub_assign(&mut self, other: Self) {
        *self = self.difference(other);
    }
}

impl<T: MidiSlot> IntoIterator for &MidiSet<T> {
    type Item = T;
    type IntoIter = MidiSetIter<T>;

    fn into_iter(self) -> MidiSetIter<T> {
        self.iter()
    }
}

impl<T: MidiSlot> IntoIterator for MidiSet<T> {
    type Item = T;
    type IntoIter = MidiSetIter<T>;

    fn into_iter(self) -> MidiSetIter<T> {
        self.iter()
    }
}

impl<T: MidiSlot> FromIterator<T> for MidiSet<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        let mut set = Self::EMPTY;
        set.extend(items);
        set
    }
}

impl<T: MidiSlot, const N: usize> From<[T; N]> for MidiSet<T> {
    fn from(items: [T; N]) -> Self {
        items.into_iter().collect()
    }
}

impl<T: MidiSlot> Extend<T> for MidiSet<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        for item in items {
            self.insert(item);
        }
    }
}

impl<T: MidiSlot> Clone for MidiSet<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: MidiSlot> Copy for MidiSet<T> {}

impl<T: MidiSlot> Default for MidiSet<T> {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl<T: MidiSlot> PartialEq for MidiSet<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T: MidiSlot> Eq for MidiSet<T> {}

impl<T: MidiSlot> Hash for MidiSet<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

impl<T: MidiSlot + fmt::Debug> fmt::Debug for MidiSet<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// A set is its bits.
#[cfg(feature = "serde")]
impl<T: MidiSlot> serde::Serialize for MidiSet<T>
where
    T::Word: serde::Serialize,
{
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// Bits past the range are refused, not dropped.
#[cfg(feature = "serde")]
impl<'de, T: MidiSlot> serde::Deserialize<'de> for MidiSet<T>
where
    T::Word: serde::Deserialize<'de>,
{
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bits = T::Word::deserialize(deserializer)?;
        let set = Self::from_bits(bits);
        if set.0 == bits {
            Ok(set)
        } else {
            Err(serde::de::Error::custom(
                "a bit of the set is past its range",
            ))
        }
    }
}
