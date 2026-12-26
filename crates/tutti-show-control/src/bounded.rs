//! Collections whose room is fixed when they are made, so that nothing filled later allocates.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

/// A first-in, first-out queue of at most `capacity` items.
#[derive(Debug)]
pub(crate) struct Queue<T> {
    items: VecDeque<T>,
    capacity: usize,
}

impl<T> Queue<T> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            items: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Adds `item` at the back, or gives it back when the queue is full.
    pub(crate) fn push(&mut self, item: T) -> Result<(), T> {
        if self.items.len() == self.capacity {
            return Err(item);
        }
        self.items.push_back(item);
        Ok(())
    }

    pub(crate) fn pop(&mut self) -> Option<T> {
        self.items.pop_front()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn is_full(&self) -> bool {
        self.room() == 0
    }

    /// How many more items there is room for.
    pub(crate) fn room(&self) -> usize {
        self.capacity - self.items.len()
    }
}

/// A list of at most `capacity` items, in an order its owner keeps.
#[derive(Debug)]
pub(crate) struct Table<T> {
    items: Vec<T>,
    capacity: usize,
}

impl<T> Table<T> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            items: Vec::with_capacity(capacity),
            capacity,
        }
    }

    pub(crate) fn is_full(&self) -> bool {
        self.items.len() == self.capacity
    }

    /// Takes out the item at `at`, which is within the table.
    pub(crate) fn remove(&mut self, at: usize) {
        self.items.remove(at);
    }

    /// Puts `item` before the one at `at`, or gives it back when the table is full.
    pub(crate) fn insert(&mut self, at: usize, item: T) -> Result<(), T> {
        if self.is_full() {
            return Err(item);
        }
        self.items.insert(at, item);
        Ok(())
    }

    /// Adds `item` at the end, or gives it back when the table is full.
    pub(crate) fn push(&mut self, item: T) -> Result<(), T> {
        self.insert(self.items.len(), item)
    }
}

impl<T> Table<T> {
    pub(crate) fn retain(&mut self, keep: impl FnMut(&T) -> bool) {
        self.items.retain(keep);
    }

    pub(crate) fn clear(&mut self) {
        self.items.clear();
    }
}

impl<T> core::ops::Deref for Table<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.items
    }
}

impl<T> core::ops::DerefMut for Table<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.items
    }
}
