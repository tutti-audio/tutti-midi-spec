//! A list kept inline with a capacity fixed by the type: the storage of the bounded
//! fields of the Universal messages (cue numbers, names, additional information).

use core::fmt;
use core::hash::{Hash, Hasher};

/// Up to `N` items of `T`, kept inline: pushing past `N` is refused, never grown.
#[derive(Clone, Copy)]
pub(crate) struct InlineList<T: Copy, const N: usize> {
    items: [T; N],
    len: u16,
}

impl<T: Copy, const N: usize> InlineList<T, N> {
    /// The length is kept in a `u16`.
    const FITS: () = assert!(
        N <= u16::MAX as usize,
        "an InlineList holds at most 65535 items"
    );

    /// An empty list whose unused slots hold `filler`.
    pub(crate) const fn with_filler(filler: T) -> Self {
        let () = Self::FITS;
        Self {
            items: [filler; N],
            len: 0,
        }
    }

    /// The list of `items` over `filler`, or `None` for more than `N`.
    pub(crate) fn from_slice_with(filler: T, items: &[T]) -> Option<Self> {
        let mut list = Self::with_filler(filler);
        for item in items {
            list.push_within_capacity(*item).ok()?;
        }
        Some(list)
    }

    /// Adds `item`, or gives it back when the list is full.
    pub(crate) fn push_within_capacity(&mut self, item: T) -> Result<(), T> {
        let Some(slot) = self.items.get_mut(usize::from(self.len)) else {
            return Err(item);
        };
        *slot = item;
        self.len += 1;
        Ok(())
    }

    /// The items, in order, to change.
    pub(crate) fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.items[..usize::from(self.len)]
    }

    /// The items, in order.
    pub(crate) fn as_slice(&self) -> &[T] {
        &self.items[..usize::from(self.len)]
    }
}

impl<T: Copy + Default, const N: usize> InlineList<T, N> {
    /// An empty list.
    pub(crate) fn new() -> Self {
        Self::with_filler(T::default())
    }

    /// The list of `items`, or `None` for more than `N`.
    pub(crate) fn from_slice(items: &[T]) -> Option<Self> {
        Self::from_slice_with(T::default(), items)
    }
}

impl<T: Copy + Default, const N: usize> Default for InlineList<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + PartialEq, const N: usize> PartialEq for InlineList<T, N> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl<T: Copy + Eq, const N: usize> Eq for InlineList<T, N> {}

impl<T: Copy + Hash, const N: usize> Hash for InlineList<T, N> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_slice().hash(state);
    }
}

impl<T: Copy + fmt::Debug, const N: usize> fmt::Debug for InlineList<T, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_slice().fmt(f)
    }
}
