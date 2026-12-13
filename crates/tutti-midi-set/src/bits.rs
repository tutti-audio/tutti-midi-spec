//! The storage of a set: the bits a [`MidiSlot`](crate::MidiSlot) names.

use core::fmt::Debug;
use core::hash::Hash;

mod sealed {
    /// The operations on a set's bits; closes [`Bits`](super::Bits), which the crate implements
    /// for the widths a slot range needs.
    pub trait Ops: Copy + Eq + core::hash::Hash + core::fmt::Debug {
        /// No bit set.
        const EMPTY: Self;
        /// How many bits are held.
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
        /// The bits with those below `slot` cleared.
        fn at_or_above(self, slot: u8) -> Self;
        /// The lowest `n` bits set: `n` is at most `BITS`.
        fn below(n: u32) -> Self;
        /// The bits of either.
        fn or(self, other: Self) -> Self;
        /// The bits of both.
        fn and(self, other: Self) -> Self;
        /// The bits of `self` that `other` lacks.
        fn and_not(self, other: Self) -> Self;
    }
}

pub(crate) use sealed::Ops;

/// The storage of a set: a fixed number of bits, addressed by slot. It is implemented for `u16`,
/// `u32`, `u64`, `u128` and `[u128; 2]`, and no other type implements it: a [`MidiSlot`](crate::MidiSlot)
/// names the narrowest of them that holds its range. Its operations are the crate's.
pub trait Bits: sealed::Ops {}

impl<I: sealed::Ops> Bits for I {}

/// An unsigned integer storage, worked on as the `u128` it widens to.
trait Int: Copy + Eq + Hash + Debug {
    /// No bit set.
    const ZERO: Self;
    /// How many bits the integer holds.
    const BITS: u32;

    /// The integer as a `u128`.
    fn wide(self) -> u128;
    /// The low bits of `wide` that the integer holds.
    fn narrow(wide: u128) -> Self;
}

impl Int for u16 {
    const ZERO: Self = 0;
    const BITS: u32 = u16::BITS;

    fn wide(self) -> u128 {
        u128::from(self)
    }
    fn narrow(wide: u128) -> Self {
        Self::try_from(wide & u128::from(Self::MAX)).unwrap_or(0)
    }
}

impl Int for u32 {
    const ZERO: Self = 0;
    const BITS: u32 = u32::BITS;

    fn wide(self) -> u128 {
        u128::from(self)
    }
    fn narrow(wide: u128) -> Self {
        Self::try_from(wide & u128::from(Self::MAX)).unwrap_or(0)
    }
}

impl Int for u64 {
    const ZERO: Self = 0;
    const BITS: u32 = u64::BITS;

    fn wide(self) -> u128 {
        u128::from(self)
    }
    fn narrow(wide: u128) -> Self {
        Self::try_from(wide & u128::from(Self::MAX)).unwrap_or(0)
    }
}

impl Int for u128 {
    const ZERO: Self = 0;
    const BITS: u32 = u128::BITS;

    fn wide(self) -> u128 {
        self
    }
    fn narrow(wide: u128) -> Self {
        wide
    }
}

/// The slot of a `u32` bit index, which bits of at most 256 bits keeps within a `u8`.
fn slot_of(index: u32) -> u8 {
    u8::try_from(index).unwrap_or(u8::MAX)
}

impl<I: Int> sealed::Ops for I {
    const EMPTY: Self = I::ZERO;
    const BITS: u32 = <I as Int>::BITS;

    fn set(&mut self, slot: u8) {
        *self = I::narrow(self.wide() | 1 << slot);
    }
    fn clear(&mut self, slot: u8) {
        *self = I::narrow(self.wide() & !(1 << slot));
    }
    fn has(&self, slot: u8) -> bool {
        self.wide() >> slot & 1 != 0
    }
    fn count(&self) -> u32 {
        self.wide().count_ones()
    }
    fn lowest(&self) -> Option<u8> {
        (self.wide() != 0).then(|| slot_of(self.wide().trailing_zeros()))
    }
    fn highest(&self) -> Option<u8> {
        (self.wide() != 0).then(|| slot_of(127 - self.wide().leading_zeros()))
    }
    fn at_or_above(self, slot: u8) -> Self {
        I::narrow(self.wide() & (u128::MAX << slot))
    }
    fn below(n: u32) -> Self {
        I::narrow(match n {
            0 => 0,
            n => u128::MAX >> (128 - n.min(128)),
        })
    }
    fn or(self, other: Self) -> Self {
        I::narrow(self.wide() | other.wide())
    }
    fn and(self, other: Self) -> Self {
        I::narrow(self.wide() & other.wide())
    }
    fn and_not(self, other: Self) -> Self {
        I::narrow(self.wide() & !other.wide())
    }
}

/// 256 bits: two `u128`, the low one first.
impl sealed::Ops for [u128; 2] {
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
            <u128 as Ops>::below(n.min(128)),
            <u128 as Ops>::below(n.saturating_sub(128)),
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
