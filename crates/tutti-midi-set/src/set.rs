//! A set of the members of one small numbered range.

use core::{
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
    ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Sub, SubAssign},
};

use crate::{Iter, Slot, bits::Ops};

/// A set of values from a small numbered range, such as the 16 MIDI channels.
///
/// Each possible member is one bit of an integer. The set is `Copy`, never allocates, and always
/// visits its members lowest first.
///
/// Its methods are like those of std's `BTreeSet`. Because it is `Copy`, most take `self` by value.
/// The member type implements [`Slot`].
///
/// # Examples
///
/// Making a member type, then filling a set:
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
/// ```
///
/// `ALL` is every member of the range, here the eight pads:
///
/// ```
/// # use tutti_midi_set::{Set, Slot};
/// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
/// assert_eq!(Set::<Pad>::ALL.len(), 8);
/// ```
pub struct Set<T: Slot>(T::Bits, PhantomData<fn() -> T>);

impl<T: Slot> Set<T> {
    /// The set with no members.
    pub const EMPTY: Self = Self(<T::Bits as Ops>::EMPTY, PhantomData);
    /// The set with every member of the range.
    pub const ALL: Self = Self(T::SLOTS, PhantomData);

    /// Creates a set from raw bits, where bit `n` stands for the member at position `n`.
    ///
    /// Returns `None` if a bit is set that has no member (see [`Slot::SLOTS`]). Use
    /// [`masked`](Self::masked) to drop such bits instead.
    ///
    /// # Examples
    ///
    /// The range has eight pads, so bit 8 has no member:
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let set = Set::<Pad>::new(0b0000_0101).unwrap();
    /// assert_eq!(set.iter().collect::<Vec<_>>(), [Pad(0), Pad(2)]);
    /// assert_eq!(set.bits(), 0b0000_0101);
    /// assert_eq!(Set::<Pad>::new(0x0100), None);
    ///
    /// // `masked` ignores that bit.
    /// assert!(Set::<Pad>::masked(0x0100).is_empty());
    /// ```
    #[must_use]
    pub fn new(bits: T::Bits) -> Option<Self> {
        (bits.and(T::SLOTS) == bits).then_some(Self(bits, PhantomData))
    }

    /// Creates a set from raw bits, ignoring bits that have no member.
    ///
    /// See [`new`](Self::new) for an example of both.
    #[must_use]
    pub fn masked(bits: T::Bits) -> Self {
        Self(bits.and(T::SLOTS), PhantomData)
    }

    /// Returns the raw bits: bit `n` is the member at position `n`.
    ///
    /// See [`new`](Self::new) for an example.
    #[must_use]
    pub const fn bits(self) -> T::Bits {
        self.0
    }

    /// Adds `item` to the set.
    ///
    /// Returns `true` if the set did not already contain it.
    ///
    /// # Examples
    ///
    /// A second insert changes nothing:
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let mut pads = Set::<Pad>::EMPTY;
    /// assert!(pads.insert(Pad(3)));
    /// assert!(!pads.insert(Pad(3)));
    /// assert_eq!(pads.len(), 1);
    /// ```
    #[inline]
    pub fn insert(&mut self, item: T) -> bool {
        let was = self.contains(item);
        self.0.set(item.position());
        !was
    }

    /// Removes `item` from the set.
    ///
    /// Returns `true` if it was in the set.
    ///
    /// # Examples
    ///
    /// The second removal finds nothing:
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let mut pads = Set::from([Pad(3)]);
    /// assert!(pads.remove(Pad(3)));
    /// assert!(!pads.remove(Pad(3)));
    /// ```
    #[inline]
    pub fn remove(&mut self, item: T) -> bool {
        let was = self.contains(item);
        self.0.clear(item.position());
        was
    }

    /// Returns `true` if the set contains `item`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let pads = Set::from([Pad(3)]);
    /// assert!(pads.contains(Pad(3)));
    /// assert!(!pads.contains(Pad(4)));
    /// ```
    #[inline]
    #[must_use]
    pub fn contains(self, item: T) -> bool {
        self.0.has(item.position())
    }

    /// Returns `true` if the set has no members.
    ///
    /// See [`new`](Self::new) for an example.
    #[inline]
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.0 == <T::Bits as Ops>::EMPTY
    }

    /// Returns the number of members.
    ///
    /// See [`Set`](Set#examples) for an example.
    #[inline]
    #[must_use]
    pub fn len(self) -> usize {
        self.0.count() as usize
    }

    /// Removes every member.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let mut pads = Set::<Pad>::ALL;
    /// pads.clear();
    /// assert!(pads.is_empty());
    /// ```
    #[inline]
    pub fn clear(&mut self) {
        self.0 = <T::Bits as Ops>::EMPTY;
    }

    /// Returns the lowest member, or `None` if the set is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let pads = Set::from([Pad(5), Pad(2)]);
    /// assert_eq!(pads.first(), Some(Pad(2)));
    /// assert_eq!(pads.last(), Some(Pad(5)));
    /// assert_eq!(Set::<Pad>::EMPTY.first(), None);
    /// ```
    #[inline]
    #[must_use]
    pub fn first(self) -> Option<T> {
        self.0.lowest().and_then(T::from_position)
    }

    /// Returns the highest member, or `None` if the set is empty.
    ///
    /// See [`first`](Self::first) for an example.
    #[inline]
    #[must_use]
    pub fn last(self) -> Option<T> {
        self.0.highest().and_then(T::from_position)
    }

    /// Returns an iterator over the members, lowest first.
    ///
    /// # Examples
    ///
    /// The order of insertion does not matter:
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let pads = Set::from([Pad(5), Pad(2)]);
    /// assert_eq!(pads.iter().collect::<Vec<_>>(), [Pad(2), Pad(5)]);
    /// assert_eq!(pads.iter().next_back(), Some(Pad(5)));
    /// ```
    #[inline]
    #[must_use]
    pub fn iter(self) -> Iter<T> {
        Iter::new(self.0)
    }

    /// Returns an iterator over the members at or above `from`, lowest first.
    ///
    /// `from` does not have to be in the set.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let pads = Set::from([Pad(1), Pad(4), Pad(6)]);
    /// assert_eq!(pads.iter_from(Pad(2)).collect::<Vec<_>>(), [Pad(4), Pad(6)]);
    /// ```
    #[inline]
    #[must_use]
    pub fn iter_from(self, from: T) -> Iter<T> {
        Iter::new(self.0.at_or_above(from.position()))
    }

    /// Returns the members that are in either set.
    ///
    /// `a | b` is the same.
    ///
    /// # Examples
    ///
    /// The three ways to combine two sets, side by side:
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let a = Set::from([Pad(1), Pad(2)]);
    /// let b = Set::from([Pad(2), Pad(3)]);
    ///
    /// assert_eq!(a.union(b), Set::from([Pad(1), Pad(2), Pad(3)]));
    /// assert_eq!(a.intersection(b), Set::from([Pad(2)]));
    /// assert_eq!(a.difference(b), Set::from([Pad(1)]));
    /// ```
    #[inline]
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        Self(self.0.or(other.0), PhantomData)
    }

    /// Returns the members that are in both sets.
    ///
    /// `a & b` is the same. See [`union`](Self::union) for an example.
    #[inline]
    #[must_use]
    pub fn intersection(self, other: Self) -> Self {
        Self(self.0.and(other.0), PhantomData)
    }

    /// Returns the members of this set that are not in `other`.
    ///
    /// `a - b` is the same. See [`union`](Self::union) for an example.
    #[inline]
    #[must_use]
    pub fn difference(self, other: Self) -> Self {
        Self(self.0.and_not(other.0), PhantomData)
    }

    /// Returns `true` if every member of `self` is also in `other`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// let small = Set::from([Pad(1)]);
    /// let big = Set::from([Pad(1), Pad(2)]);
    ///
    /// assert!(small.is_subset(big));
    /// assert!(big.is_superset(small));
    /// assert!(!big.is_subset(small));
    /// assert!(small.is_disjoint(Set::from([Pad(7)])));
    /// ```
    #[inline]
    #[must_use]
    pub fn is_subset(self, other: Self) -> bool {
        self.difference(other).is_empty()
    }

    /// Returns `true` if every member of `other` is also in `self`.
    ///
    /// See [`is_subset`](Self::is_subset) for an example.
    #[inline]
    #[must_use]
    pub fn is_superset(self, other: Self) -> bool {
        other.is_subset(self)
    }

    /// Returns `true` if the two sets have no member in common.
    ///
    /// See [`is_subset`](Self::is_subset) for an example.
    #[inline]
    #[must_use]
    pub fn is_disjoint(self, other: Self) -> bool {
        self.intersection(other).is_empty()
    }
}

impl<T: Slot<Bits = u128>> Set<T> {
    /// Returns the set with these bits, in a `const`: [`new`](Self::new) for a `u128`. `None`
    /// where a bit is outside [`Slot::SLOTS`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug)]
    /// # struct Number(u8);
    /// # impl Slot for Number {
    /// #     type Bits = u128;
    /// #     const SLOTS: u128 = 0xFF;
    /// #     fn position(self) -> u8 {
    /// #         self.0
    /// #     }
    /// #     fn from_position(slot: u8) -> Option<Self> {
    /// #         (slot < 8).then_some(Self(slot))
    /// #     }
    /// # }
    ///
    /// const SECOND: Option<Set<Number>> = Set::from_u128(2);
    /// assert!(SECOND.is_some_and(|set| set.contains(Number(1)) && set.len() == 1));
    /// assert_eq!(Set::<Number>::from_u128(256), None);
    /// ```
    #[must_use]
    pub const fn from_u128(bits: u128) -> Option<Self> {
        if bits & T::SLOTS == bits {
            Some(Self(bits, PhantomData))
        } else {
            None
        }
    }
}

impl<T: Slot<Bits = u16>> Set<T> {
    /// Creates a set from raw bits in a `const`.
    ///
    /// This is [`new`](Set::new) for ranges of at most 16 positions, such as the MIDI channels.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_set::{Set, Slot};
    /// # #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
