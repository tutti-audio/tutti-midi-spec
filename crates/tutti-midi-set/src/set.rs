//! A set of the members of one small numbered range.

use core::{
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
};

use tutti_ump::stream::{FunctionBlockCount, FunctionBlockId};

use crate::{MidiSetIter, MidiSlot, word::Word};

/// A set of the members of one small range, one bit each: the sixteen [`MidiChannel`]s or
/// [`MidiGroup`]s, the thirty-two [`FunctionBlockId`]s, the 128 [`NoteNumber`]s, the 256
/// [`Sysex8StreamId`]s. It is `Copy`, and holds no allocation.
pub struct MidiSet<T: MidiSlot>(T::Word, PhantomData<T>);

impl<T: MidiSlot> MidiSet<T> {
    /// No member.
    pub const EMPTY: Self = Self(<T::Word as Word>::EMPTY, PhantomData);
    /// Every member of the range.
    pub const ALL: Self = Self(<T::Word as Word>::ALL, PhantomData);

    /// The set whose bit `n` is the member of slot `n`.
    #[must_use]
    pub const fn from_bits(bits: T::Word) -> Self {
        Self(bits, PhantomData)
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

    /// Adds every member of `other`.
    #[inline]
    pub fn union_with(&mut self, other: Self) {
        self.0 = self.0.or(other.0);
    }

    /// The first member at or after `from`, or `None`: a walk that may remove what it has
    /// passed.
    #[inline]
    #[must_use]
    pub fn next_from(self, from: T) -> Option<T> {
        self.0
            .at_or_above(from.slot())
            .lowest()
            .and_then(T::from_slot)
    }

    /// The members, lowest first.
    #[inline]
    pub fn iter(self) -> MidiSetIter<T> {
        MidiSetIter::new(self.0)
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

impl<T: MidiSlot> fmt::Debug for MidiSet<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("MidiSet").field(&self.0).finish()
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

#[cfg(feature = "serde")]
impl<'de, T: MidiSlot> serde::Deserialize<'de> for MidiSet<T>
where
    T::Word: serde::Deserialize<'de>,
{
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        T::Word::deserialize(deserializer).map(Self::from_bits)
    }
}
