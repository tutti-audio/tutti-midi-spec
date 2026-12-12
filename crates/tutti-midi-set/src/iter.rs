//! The members of a set, lowest first.

use core::{fmt, iter::FusedIterator, marker::PhantomData};

use crate::{MidiSlot, word::Word};

/// The members of a [`MidiSet`](crate::MidiSet), lowest first.
pub struct MidiSetIter<T: MidiSlot> {
    bits: T::Word,
    slots: PhantomData<T>,
}

impl<T: MidiSlot> MidiSetIter<T> {
    pub(crate) const fn new(bits: T::Word) -> Self {
        Self {
            bits,
            slots: PhantomData,
        }
    }
}

impl<T: MidiSlot> Iterator for MidiSetIter<T> {
    type Item = T;

    fn next(&mut self) -> Option<T> {
        let slot = self.bits.lowest()?;
        self.bits.clear(slot);
        T::from_slot(slot)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.bits.count() as usize;
        (n, Some(n))
    }
}

impl<T: MidiSlot> DoubleEndedIterator for MidiSetIter<T> {
    fn next_back(&mut self) -> Option<T> {
        let slot = self.bits.highest()?;
        self.bits.clear(slot);
        T::from_slot(slot)
    }
}

impl<T: MidiSlot> ExactSizeIterator for MidiSetIter<T> {}
impl<T: MidiSlot> FusedIterator for MidiSetIter<T> {}

impl<T: MidiSlot> Clone for MidiSetIter<T> {
    fn clone(&self) -> Self {
        Self {
            bits: self.bits,
            slots: PhantomData,
        }
    }
}

impl<T: MidiSlot> fmt::Debug for MidiSetIter<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("MidiSetIter").field(&self.bits).finish()
    }
}
