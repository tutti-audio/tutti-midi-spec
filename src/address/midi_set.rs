//! [`MidiSet`]: a subset of the sixteen channels or groups, one bit each, over the
//! [`MidiSlot`] its members implement. [`FunctionBlockSet`]: a subset of the thirty-two
//! Function Block numbers.

use core::{
    fmt,
    hash::{Hash, Hasher},
    iter::FusedIterator,
    marker::PhantomData,
};

use crate::{FunctionBlockCount, FunctionBlockId, MidiChannel, MidiGroup};

mod sealed {
    pub trait Sealed {}
}

/// A value that names one of sixteen slots: a [`MidiChannel`] or a [`MidiGroup`].
pub trait MidiSlot: sealed::Sealed + Copy {
    /// The member's slot, 0 to 15.
    fn slot(self) -> u8;

    /// The member of slot `slot`, which is below 16.
    fn from_slot(slot: u8) -> Self;
}

impl sealed::Sealed for MidiChannel {}

impl MidiSlot for MidiChannel {
    fn slot(self) -> u8 {
        self.get()
    }

    fn from_slot(slot: u8) -> Self {
        Self::masked(slot)
    }
}

impl sealed::Sealed for MidiGroup {}

impl MidiSlot for MidiGroup {
    fn slot(self) -> u8 {
        self.get()
    }

    fn from_slot(slot: u8) -> Self {
        Self::masked(slot)
    }
}

/// A subset of the sixteen [`MidiChannel`]s or the sixteen [`MidiGroup`]s, one bit each.
pub struct MidiSet<T>(u16, PhantomData<T>);

impl<T: MidiSlot> MidiSet<T> {
    /// No member.
    pub const EMPTY: Self = Self(0, PhantomData);
    /// All sixteen.
    pub const ALL: Self = Self(u16::MAX, PhantomData);

    /// Adds `item`; whether it was not a member before.
    #[inline]
    pub fn insert(&mut self, item: T) -> bool {
        let was = self.contains(item);
        self.0 |= 1 << item.slot();
        !was
    }

    /// Removes `item`; whether it was a member.
    #[inline]
    pub fn remove(&mut self, item: T) -> bool {
        let was = self.contains(item);
        self.0 &= !(1 << item.slot());
        was
    }

    /// Whether `item` is a member.
    #[inline]
    #[must_use]
    pub fn contains(self, item: T) -> bool {
        self.0 >> item.slot() & 1 != 0
    }

    /// Whether there is no member.
    #[inline]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The members, lowest first.
    #[inline]
    pub fn iter(self) -> MidiSetIter<T> {
        MidiSetIter {
            bits: self.0,
            slots: PhantomData,
        }
    }
}

/// The members of a [`MidiSet`], lowest first.
pub struct MidiSetIter<T> {
    bits: u16,
    slots: PhantomData<T>,
}

impl<T: MidiSlot> Iterator for MidiSetIter<T> {
    type Item = T;

    fn next(&mut self) -> Option<T> {
        if self.bits == 0 {
            return None;
        }
        let slot = self.bits.trailing_zeros() as u8;
        self.bits &= self.bits - 1;
        Some(T::from_slot(slot))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.bits.count_ones() as usize;
        (n, Some(n))
    }
}

impl<T: MidiSlot> DoubleEndedIterator for MidiSetIter<T> {
    fn next_back(&mut self) -> Option<T> {
        if self.bits == 0 {
            return None;
        }
        let slot = 15 - self.bits.leading_zeros() as u8;
        self.bits &= !(1 << slot);
        Some(T::from_slot(slot))
    }
}

impl<T: MidiSlot> ExactSizeIterator for MidiSetIter<T> {}
impl<T: MidiSlot> FusedIterator for MidiSetIter<T> {}

impl<T> Clone for MidiSetIter<T> {
    fn clone(&self) -> Self {
        Self {
            bits: self.bits,
            slots: PhantomData,
        }
    }
}

impl<T> fmt::Debug for MidiSetIter<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("MidiSetIter")
            .field(&format_args!("{:#018b}", self.bits))
            .finish()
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

impl<T> Clone for MidiSet<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for MidiSet<T> {}

impl<T> Default for MidiSet<T> {
    fn default() -> Self {
        Self(0, PhantomData)
    }
}

impl<T> PartialEq for MidiSet<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Eq for MidiSet<T> {}

impl<T> Hash for MidiSet<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

impl<T> fmt::Debug for MidiSet<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("MidiSet")
            .field(&format_args!("{:#018b}", self.0))
            .finish()
    }
}

/// A set of [`FunctionBlockId`]s: 32 bits wide, one for each block number 0 to 31.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FunctionBlockSet(u32);

impl FunctionBlockSet {
    /// No member.
    pub const EMPTY: Self = Self(0);

    /// Adds `block`; whether it was not a member before.
    #[inline]
    pub const fn insert(&mut self, block: FunctionBlockId) -> bool {
        let was = self.contains(block);
        self.0 |= 1 << block.get();
        !was
    }

    /// Removes `block`; whether it was a member.
    #[inline]
    pub const fn remove(&mut self, block: FunctionBlockId) -> bool {
        let was = self.contains(block);
        self.0 &= !(1 << block.get());
        was
    }

    /// Whether `block` is a member.
    #[inline]
    #[must_use]
    pub const fn contains(self, block: FunctionBlockId) -> bool {
        self.0 >> block.get() & 1 != 0
    }

    /// The members, lowest first.
    #[inline]
    pub const fn iter(self) -> FunctionBlockSetIter {
        FunctionBlockSetIter(self.0)
    }

    /// Whether every block numbered below `count` is a member. An Endpoint that
    /// declares `count` blocks numbers them from 0, so this answers whether all of
    /// them are in the set.
    #[must_use]
    pub const fn covers(self, count: FunctionBlockCount) -> bool {
        let n = count.get();
        let below = if n >= 32 { u32::MAX } else { (1u32 << n) - 1 };
        self.0 & below == below
    }
}

/// The members of a [`FunctionBlockSet`], lowest first.
#[derive(Clone, Debug)]
pub struct FunctionBlockSetIter(u32);

impl Iterator for FunctionBlockSetIter {
    type Item = FunctionBlockId;

    fn next(&mut self) -> Option<FunctionBlockId> {
        if self.0 == 0 {
            return None;
        }
        let slot = self.0.trailing_zeros() as u8;
        self.0 &= self.0 - 1;
        FunctionBlockId::new(slot)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.0.count_ones() as usize;
        (n, Some(n))
    }
}

impl DoubleEndedIterator for FunctionBlockSetIter {
    fn next_back(&mut self) -> Option<FunctionBlockId> {
        if self.0 == 0 {
            return None;
        }
        let slot = 31 - self.0.leading_zeros() as u8;
        self.0 &= !(1 << slot);
        FunctionBlockId::new(slot)
    }
}

impl ExactSizeIterator for FunctionBlockSetIter {}
impl FusedIterator for FunctionBlockSetIter {}

impl IntoIterator for &FunctionBlockSet {
    type Item = FunctionBlockId;
    type IntoIter = FunctionBlockSetIter;

    fn into_iter(self) -> FunctionBlockSetIter {
        self.iter()
    }
}

impl IntoIterator for FunctionBlockSet {
    type Item = FunctionBlockId;
    type IntoIter = FunctionBlockSetIter;

    fn into_iter(self) -> FunctionBlockSetIter {
        self.iter()
    }
}

impl FromIterator<FunctionBlockId> for FunctionBlockSet {
    fn from_iter<I: IntoIterator<Item = FunctionBlockId>>(blocks: I) -> Self {
        let mut set = Self::EMPTY;
        set.extend(blocks);
        set
    }
}

impl Extend<FunctionBlockId> for FunctionBlockSet {
    fn extend<I: IntoIterator<Item = FunctionBlockId>>(&mut self, blocks: I) {
        for block in blocks {
            self.insert(block);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_function_block_set_covers_the_blocks_below_a_count() {
        let mut set = FunctionBlockSet::EMPTY;
        assert!(set.covers(FunctionBlockCount::new(0).unwrap()));
        assert!(!set.covers(FunctionBlockCount::new(1).unwrap()));
        set.insert(FunctionBlockId::new(1).unwrap());
        assert!(!set.covers(FunctionBlockCount::new(2).unwrap()));
        set.insert(FunctionBlockId::new(0).unwrap());
        assert!(set.covers(FunctionBlockCount::new(2).unwrap()));
        assert!(!set.covers(FunctionBlockCount::new(3).unwrap()));
        for id in 0..32 {
            set.insert(FunctionBlockId::new(id).unwrap());
        }
        assert!(set.covers(FunctionBlockCount::MAX));
    }

    #[test]
    fn a_set_holds_each_member_once_and_iterates_them_in_order() {
        let mut set = MidiSet::<MidiChannel>::EMPTY;
        assert!(set.is_empty());
        set.insert(MidiChannel::new(0).unwrap());
        set.insert(MidiChannel::new(15).unwrap());
        set.insert(MidiChannel::new(7).unwrap());
        assert!(
            set.iter()
                .eq([0, 7, 15].map(|raw| MidiChannel::new(raw).unwrap()))
        );
        assert!(set.remove(MidiChannel::new(7).unwrap()));
        assert!(!set.remove(MidiChannel::new(7).unwrap()));
        assert!(!set.contains(MidiChannel::new(7).unwrap()));
        assert!(set.contains(MidiChannel::new(15).unwrap()));
        assert_eq!(MidiSet::<MidiChannel>::ALL.iter().count(), 16);
        assert_eq!(MidiSet::<MidiGroup>::ALL.iter().count(), 16);
        let mut groups = MidiSet::<MidiGroup>::EMPTY;
        assert!(groups.insert(MidiGroup::new(3).unwrap()));
        assert!(!groups.insert(MidiGroup::new(3).unwrap()));
        assert_eq!(groups.iter().count(), 1);
    }

    /// A set collects from, extends with and iterates both ways like a
    /// `BTreeSet`, and its iterator knows its length.
    #[test]
    fn a_set_collects_extends_and_iterates_from_either_end() {
        fn channels<const N: usize>(raw: [u8; N]) -> [MidiChannel; N] {
            raw.map(|r| MidiChannel::new(r).unwrap())
        }
        let mut set: MidiSet<MidiChannel> = MidiSet::from_iter(channels([9, 1, 9, 12]));
        set.extend(channels([0]));
        let forward: Vec<_> = (&set).into_iter().map(MidiChannel::get).collect();
        assert_eq!(forward, [0, 1, 9, 12]);
        let backward: Vec<_> = set.iter().rev().map(MidiChannel::get).collect();
        assert_eq!(backward, [12, 9, 1, 0]);
        assert_eq!(set.iter().len(), 4);
        let mut ends = set.iter();
        assert_eq!(ends.next().map(MidiChannel::get), Some(0));
        assert_eq!(ends.next_back().map(MidiChannel::get), Some(12));
        assert_eq!(ends.len(), 2);
    }

    #[test]
    fn a_function_block_set_has_the_same_set_operations() {
        let id = |raw| FunctionBlockId::new(raw).unwrap();
        let mut set: FunctionBlockSet = [31, 0, 7, 7].map(id).into_iter().collect();
        assert_eq!(
            set.iter().map(FunctionBlockId::get).collect::<Vec<_>>(),
            [0, 7, 31]
        );
        assert_eq!(
            (&set)
                .into_iter()
                .rev()
                .map(FunctionBlockId::get)
                .collect::<Vec<_>>(),
            [31, 7, 0]
        );
        assert!(set.contains(id(7)));
        assert!(set.remove(id(7)));
        assert!(!set.remove(id(7)));
        assert!(set.insert(id(7)));
        assert!(!set.insert(id(7)));
        assert_eq!(set.iter().len(), 3);
    }
}
