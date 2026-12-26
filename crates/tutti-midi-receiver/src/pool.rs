//! Values a few owners have, out of room shared between them and made once.

use alloc::boxed::Box;
use alloc::vec;
use tutti_ump::midi2::ControlValue;

/// No entry: the end of a list.
const NONE: u16 = u16::MAX;

#[derive(Clone, Copy, Debug)]
struct Entry {
    id: u16,
    next: u16,
    value: ControlValue,
}

const UNUSED: Entry = Entry {
    id: 0,
    next: NONE,
    value: ControlValue::MIN,
};

/// One list of values for each owner, sorted by id, in one array with a free list.
///
/// Nothing is allocated after [`new`](Self::new) and no entry moves. A lookup or an insert walks
/// one owner's list, which is at most the room long.
#[derive(Clone, Debug)]
pub(crate) struct Pool {
    entries: Box<[Entry]>,
    heads: Box<[u16]>,
    free: u16,
    /// How many values there are.
    len: u16,
}

/// The entries of one owner, in the order of their ids.
pub(crate) struct Walk<'a> {
    entries: &'a [Entry],
    at: u16,
    /// No list is longer than the array, so a walk stops.
    left: usize,
}

impl Iterator for Walk<'_> {
    type Item = (u16, ControlValue);

    fn next(&mut self) -> Option<Self::Item> {
        self.left = self.left.checked_sub(1)?;
        let entry = self.entries.get(usize::from(self.at))?;
        self.at = entry.next;
        Some((entry.id, entry.value))
    }
}

impl Pool {
    /// Room for `capacity` values, at most 65 535, of `owners` owners. Allocates.
    pub(crate) fn new(owners: usize, capacity: u16) -> Self {
        let mut pool = Self {
            entries: vec![UNUSED; usize::from(capacity)].into_boxed_slice(),
            heads: vec![NONE; owners].into_boxed_slice(),
            free: NONE,
            len: 0,
        };
        pool.clear_all();
        pool
    }

    pub(crate) fn iter(&self, owner: usize) -> Walk<'_> {
        Walk {
            entries: &self.entries,
            at: self.heads[owner],
            left: self.entries.len(),
        }
    }

    pub(crate) fn get(&self, owner: usize, id: u16) -> Option<ControlValue> {
        self.iter(owner)
            .take_while(|&(at, _)| at <= id)
            .find_map(|(at, value)| (at == id).then_some(value))
    }

    /// Returns the entry before the place of `id` in the list of `owner`, and the one at it.
    fn place(&self, owner: usize, id: u16) -> (u16, u16) {
        let (mut before, mut at) = (NONE, self.heads[owner]);
        for _ in 0..self.entries.len() {
            match self.entries.get(usize::from(at)) {
                Some(entry) if entry.id < id => (before, at) = (at, entry.next),
                _ => break,
            }
        }
        (before, at)
    }

    fn link(&mut self, owner: usize, before: u16, to: u16) {
        match self.entries.get_mut(usize::from(before)) {
            Some(entry) => entry.next = to,
            None => self.heads[owner] = to,
        }
    }

    /// Gives `id` of `owner` the value `value`. Returns `false` when it is a new one and the
    /// pool is full: nothing is evicted.
    pub(crate) fn insert(&mut self, owner: usize, id: u16, value: ControlValue) -> bool {
        let (before, at) = self.place(owner, id);
        if let Some(entry) = self.entries.get_mut(usize::from(at))
            && entry.id == id
        {
            entry.value = value;
            return true;
        }
        let taken = self.free;
        let Some(entry) = self.entries.get_mut(usize::from(taken)) else {
            return false;
        };
        self.free = entry.next;
        self.len = self.len.saturating_add(1);
        *entry = Entry {
            id,
            next: at,
            value,
        };
        self.link(owner, before, taken);
        true
    }

    /// Removes `id` of `owner`. Returns whether it was there.
    pub(crate) fn remove(&mut self, owner: usize, id: u16) -> bool {
        let (before, at) = self.place(owner, id);
        let Some(&entry) = self.entries.get(usize::from(at)) else {
            return false;
        };
        if entry.id != id {
            return false;
        }
        self.link(owner, before, entry.next);
        self.entries[usize::from(at)].next = self.free;
        self.free = at;
        self.len = self.len.saturating_sub(1);
        true
    }

    /// Removes every value of `owner`.
    pub(crate) fn clear(&mut self, owner: usize) {
        let mut at = core::mem::replace(&mut self.heads[owner], NONE);
        for _ in 0..self.entries.len() {
            let Some(entry) = self.entries.get_mut(usize::from(at)) else {
                break;
            };
            let next = core::mem::replace(&mut entry.next, self.free);
            self.free = at;
            self.len = self.len.saturating_sub(1);
            at = next;
        }
    }

    /// Removes every value.
    pub(crate) fn clear_all(&mut self) {
        self.heads.fill(NONE);
        let count = self.entries.len();
        for (index, entry) in self.entries.iter_mut().enumerate() {
            // The last one ends the free list; `count` is at most `NONE`.
            entry.next = u16::try_from(index + 1)
                .ok()
                .filter(|_| index + 1 < count)
                .unwrap_or(NONE);
        }
        self.free = if count == 0 { NONE } else { 0 };
        self.len = 0;
    }

    /// Whether no owner has a value.
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Makes the values of `to` those of `from`. Returns how many there was no room for.
    pub(crate) fn copy_owner(&mut self, from: usize, to: usize) -> u64 {
        if from == to {
            return 0;
        }
        self.clear(to);
        let (mut at, mut refused) = (self.heads[from], 0);
        for _ in 0..self.entries.len() {
            let Some(&entry) = self.entries.get(usize::from(at)) else {
                break;
            };
            refused += u64::from(!self.insert(to, entry.id, entry.value));
            at = entry.next;
        }
        refused
    }

    /// Makes `self` hold what `from` holds. Returns `false`, changing nothing, when they were
    /// made with other room. Allocates nothing.
    pub(crate) fn copy_from(&mut self, from: &Self) -> bool {
        if self.entries.len() != from.entries.len() || self.heads.len() != from.heads.len() {
            return false;
        }
        self.entries.copy_from_slice(&from.entries);
        self.heads.copy_from_slice(&from.heads);
        self.free = from.free;
        self.len = from.len;
        true
    }
}

/// Two pools are equal when every owner has the same values, wherever they lie.
impl PartialEq for Pool {
    fn eq(&self, other: &Self) -> bool {
        self.heads.len() == other.heads.len()
            && (0..self.heads.len()).all(|owner| self.iter(owner).eq(other.iter(owner)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn values(pool: &Pool, owner: usize) -> Vec<(u16, u32)> {
        pool.iter(owner)
            .map(|(id, value)| (id, value.get()))
            .collect()
    }

    fn value(raw: u32) -> ControlValue {
        ControlValue::new(raw)
    }

    #[test]
    fn a_full_pool_refuses_a_new_id_and_takes_a_new_value_of_an_old_one() {
        let mut pool = Pool::new(2, 3);
        assert!(pool.insert(0, 5, value(1)));
        assert!(pool.insert(0, 1, value(2)));
        assert!(pool.insert(1, 5, value(3)));
        assert!(!pool.insert(1, 6, value(4)));
        assert!(pool.insert(0, 5, value(9)));
        assert_eq!(values(&pool, 0), [(1, 2), (5, 9)]);
        assert_eq!(values(&pool, 1), [(5, 3)]);
        assert!(pool.remove(0, 1));
        assert!(!pool.remove(0, 1));
        assert!(pool.insert(1, 4, value(4)));
        assert_eq!(values(&pool, 1), [(4, 4), (5, 3)]);
        assert_eq!(pool.get(1, 5), Some(value(3)));
        assert_eq!(pool.get(1, 6), None);
    }

    /// Against a sorted map as the model, through every operation that moves an entry.
    #[test]
    fn a_pool_holds_what_a_map_of_the_same_room_holds() {
        use alloc::collections::BTreeMap;
        use alloc::vec::Vec;
        let (owners, room) = (3, 17_u16);
        let mut pool = Pool::new(owners, room);
        let mut model: BTreeMap<(usize, u16), u32> = BTreeMap::new();
        let mut seed = 0x9E37_79B9_u64;
        let mut next = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % below
        };
        for step in 0..20_000_u32 {
            let (owner, other) = (next(3) as usize, next(3) as usize);
            let id = next(9) as u16;
            match next(16) {
                0 => {
                    pool.clear(owner);
                    model.retain(|key, _| key.0 != owner);
                }
                1 => {
                    let copied: Vec<_> = model
                        .range((owner, 0)..=(owner, u16::MAX))
                        .map(|(&(_, id), &value)| (id, value))
                        .collect();
                    let refused = pool.copy_owner(owner, other);
                    if owner != other {
                        model.retain(|key, _| key.0 != other);
                        let fits = usize::from(room) - model.len();
                        for &(id, value) in copied.iter().take(fits) {
                            model.insert((other, id), value);
                        }
                        assert_eq!(refused, copied.len().saturating_sub(fits) as u64);
                    }
                }
                2..=5 => {
                    let was = model.remove(&(owner, id)).is_some();
                    assert_eq!(pool.remove(owner, id), was, "step {step}");
                }
                _ => {
                    let fits = model.contains_key(&(owner, id)) || model.len() < usize::from(room);
                    assert_eq!(pool.insert(owner, id, value(step)), fits, "step {step}");
                    if fits {
                        model.insert((owner, id), step);
                    }
                }
            }
            for owner in 0..owners {
                let expected: Vec<_> = model
                    .range((owner, 0)..=(owner, u16::MAX))
                    .map(|(&(_, id), &value)| (id, value))
                    .collect();
                assert_eq!(values(&pool, owner), expected, "step {step}");
            }
        }
        let mut copy = Pool::new(owners, room);
        assert!(copy.copy_from(&pool));
        assert_eq!(copy, pool);
        assert!(!Pool::new(owners, room + 1).copy_from(&pool));
    }
}
