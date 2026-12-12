//! The storage of a set: the word a [`MidiSlot`](crate::MidiSlot) names. The module is private, so
//! no other crate can implement [`Word`].

use core::fmt::Debug;
use core::hash::Hash;

/// The storage of a set: a fixed number of bits, addressed by slot.
pub trait Word: Copy + Eq + Hash + Debug {
    /// No bit set.
    const EMPTY: Self;
    /// How many bits the word holds.
    const BITS: u32;

    /// Sets the bit of `slot`.
    fn set(&mut self, slot: u8);
    /// Clears the bit of `slot`.
    fn clear(&mut self, slot: u8);
    /// Whether the bit of `slot` is set.
    fn has(&self, slot: u8) -> bool;
    /// How many bits are set.
    fn count(&self) -> u32;
    /// The lowest set slot.
    fn lowest(&self) -> Option<u8>;
    /// The highest set slot.
    fn highest(&self) -> Option<u8>;
    /// The word with the bits below `slot` cleared.
    fn at_or_above(self, slot: u8) -> Self;
    /// The word with the lowest `n` bits set: `n` is at most `BITS`.
    fn below(n: u32) -> Self;
    /// The bits of either word.
    fn or(self, other: Self) -> Self;
    /// The bits of both words.
    fn and(self, other: Self) -> Self;
    /// The bits of `self` that `other` lacks.
    fn and_not(self, other: Self) -> Self;
}

macro_rules! word_of_integer {
    ($($int:ty),*) => {$(
        impl Word for $int {
            const EMPTY: Self = 0;
            const BITS: u32 = <$int>::BITS;

            fn set(&mut self, slot: u8) {
                *self |= 1 << slot;
            }
            fn clear(&mut self, slot: u8) {
                *self &= !(1 << slot);
            }
            fn has(&self, slot: u8) -> bool {
                *self >> slot & 1 != 0
            }
            fn count(&self) -> u32 {
                self.count_ones()
            }
            fn lowest(&self) -> Option<u8> {
                (*self != 0).then(|| self.trailing_zeros() as u8)
            }
            fn highest(&self) -> Option<u8> {
                (*self != 0).then(|| (<$int>::BITS - 1 - self.leading_zeros()) as u8)
            }
            fn at_or_above(self, slot: u8) -> Self {
                self & (<$int>::MAX << slot)
            }
            fn below(n: u32) -> Self {
                if n >= <$int>::BITS { <$int>::MAX } else { (1 << n) - 1 }
            }
            fn or(self, other: Self) -> Self {
                self | other
            }
            fn and(self, other: Self) -> Self {
                self & other
            }
            fn and_not(self, other: Self) -> Self {
                self & !other
            }
        }
    )*};
}

word_of_integer!(u16, u32, u64, u128);

/// 256 bits: two `u128`, the low one first.
impl Word for [u128; 2] {
    const EMPTY: Self = [0; 2];
    const BITS: u32 = 256;

    fn set(&mut self, slot: u8) {
        self[usize::from(slot / 128)].set(slot % 128);
    }
    fn clear(&mut self, slot: u8) {
        self[usize::from(slot / 128)].clear(slot % 128);
    }
    fn has(&self, slot: u8) -> bool {
        self[usize::from(slot / 128)].has(slot % 128)
    }
    fn count(&self) -> u32 {
        self[0].count() + self[1].count()
    }
    fn lowest(&self) -> Option<u8> {
        self[0]
            .lowest()
            .or_else(|| self[1].lowest().map(|slot| slot + 128))
    }
    fn highest(&self) -> Option<u8> {
        self[1]
            .highest()
            .map(|slot| slot + 128)
            .or_else(|| self[0].highest())
    }
    fn at_or_above(self, slot: u8) -> Self {
        if slot < 128 {
            [self[0].at_or_above(slot), self[1]]
        } else {
            [0, self[1].at_or_above(slot - 128)]
        }
    }
    fn below(n: u32) -> Self {
        [
            <u128 as Word>::below(n.min(128)),
            <u128 as Word>::below(n.saturating_sub(128)),
        ]
    }
    fn or(self, other: Self) -> Self {
        [self[0] | other[0], self[1] | other[1]]
    }
    fn and(self, other: Self) -> Self {
        [self[0] & other[0], self[1] & other[1]]
    }
    fn and_not(self, other: Self) -> Self {
        [self[0] & !other[0], self[1] & !other[1]]
    }
}
