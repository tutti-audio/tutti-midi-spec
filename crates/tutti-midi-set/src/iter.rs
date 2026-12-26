//! The members of a set, lowest first.

use core::{fmt, iter::FusedIterator, marker::PhantomData};

use crate::{Slot, bits::Ops};

/// An iterator over the members of a [`Set`](crate::Set), lowest first.
///
/// It is created by [`Set::iter`](crate::Set::iter) and [`Set::iter_from`](crate::Set::iter_from).
pub struct Iter<T: Slot> {
    bits: T::Bits,
    slots: PhantomData<T>,
}

impl<T: Slot> Iter<T> {
    pub(crate) const fn new(bits: T::Bits) -> Self {
        Self {
            bits,
            slots: PhantomData,
        }
    }
}

impl<T: Slot> Iterator for Iter<T> {
    type Item = T;

    fn next(&mut self) -> Option<T> {
        let slot = self.bits.lowest()?;
        self.bits.clear(slot);
        T::from_position(slot)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.bits.count() as usize;
        (n, Some(n))
    }
}

impl<T: Slot> DoubleEndedIterator for Iter<T> {
    fn next_back(&mut self) -> Option<T> {
        let slot = self.bits.highest()?;
        self.bits.clear(slot);
        T::from_position(slot)
    }
}

impl<T: Slot> ExactSizeIterator for Iter<T> {}
impl<T: Slot> FusedIterator for Iter<T> {}

impl<T: Slot> Clone for Iter<T> {
    fn clone(&self) -> Self {
        Self {
            bits: self.bits,
            slots: PhantomData,
        }
    }
}

impl<T: Slot> fmt::Debug for Iter<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Iter").field(&self.bits).finish()
    }
}
