//! Where the note of an id is, found without walking the notes.

use alloc::boxed::Box;
use alloc::vec;
use core::hash::{Hash, Hasher};

/// No node.
const NONE: u32 = u32::MAX;

/// One note: its id and the number it is a note of.
#[derive(Debug, Clone, Copy)]
struct Node<Id> {
    id: Option<Id>,
    at: u32,
    next: u32,
}

/// The number each note is one of, by the note's id: a hash table with a chain for each bucket,
/// twice as many buckets as notes, made once. It holds one node for each note, so a lookup
/// walks the few that share its bucket however many notes there are.
#[derive(Debug, Clone)]
pub(super) struct Ids<Id> {
    heads: Box<[u32]>,
    nodes: Box<[Node<Id>]>,
    free: u32,
}

/// FNV-1a over what an id hashes.
struct Fnv(u64);

impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn write_u32(&mut self, value: u32) {
        // One step for the whole word: ids are mostly counters.
        self.0 = (self.0 ^ u64::from(value)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

impl<Id: Copy + Eq + Hash> Ids<Id> {
    /// Room for `notes` notes. Allocates.
    pub(super) fn new(notes: usize) -> Self {
        let buckets = if notes == 0 {
            0
        } else {
            (2 * notes).next_power_of_two()
        };
        let free = Node {
            id: None,
            at: 0,
            next: NONE,
        };
        let mut ids = Self {
            heads: vec![NONE; buckets].into_boxed_slice(),
            nodes: vec![free; notes].into_boxed_slice(),
            free: NONE,
        };
        ids.clear();
        ids
    }

    fn bucket(&self, id: Id) -> usize {
        let mut hasher = Fnv(0xcbf2_9ce4_8422_2325);
        id.hash(&mut hasher);
        let hash = hasher.finish();
        // The high bits of a product are the mixed ones; the bucket count is a power of two.
        ((hash ^ (hash >> 32)) as usize) & self.heads.len().wrapping_sub(1)
    }

    /// Adds the note `id` of number `at`. There is room: a node for each note there can be.
    pub(super) fn insert(&mut self, id: Id, at: usize) {
        let bucket = self.bucket(id);
        let index = self.free;
        let (Some(head), Some(node)) = (
            self.heads.get_mut(bucket),
            self.nodes.get_mut(index as usize),
        ) else {
            debug_assert!(false, "a node for each note");
            return;
        };
        self.free = node.next;
        *node = Node {
            id: Some(id),
            at: at as u32,
            next: *head,
        };
        *head = index;
    }

    /// Takes out one note `id` of number `at`, if there is one.
    pub(super) fn remove(&mut self, id: Id, at: usize) {
        let bucket = self.bucket(id);
        let Some(&head) = self.heads.get(bucket) else {
            return;
        };
        let (mut before, mut index) = (NONE, head);
        for _ in 0..self.nodes.len() {
            let Some(&node) = self.nodes.get(index as usize) else {
                return;
            };
            if node.id == Some(id) && node.at as usize == at {
                match self.nodes.get_mut(before as usize) {
                    Some(before) => before.next = node.next,
                    None => self.heads[bucket] = node.next,
                }
                self.nodes[index as usize] = Node {
                    id: None,
                    at: 0,
                    next: self.free,
                };
                self.free = index;
                return;
            }
            (before, index) = (index, node.next);
        }
    }

    /// The number a note `id` is of: the newest such note's, of those `among` accepts.
    pub(super) fn find(&self, id: Id, among: impl Fn(usize) -> bool) -> Option<usize> {
        let mut index = *self.heads.get(self.bucket(id))?;
        for _ in 0..self.nodes.len() {
            let node = self.nodes.get(index as usize)?;
            if node.id == Some(id) && among(node.at as usize) {
                return Some(node.at as usize);
            }
            index = node.next;
        }
        None
    }

    /// Takes out every note. Allocates nothing.
    pub(super) fn clear(&mut self) {
        self.heads.fill(NONE);
        let count = self.nodes.len();
        for (index, node) in self.nodes.iter_mut().enumerate() {
            *node = Node {
                id: None,
                at: 0,
                next: if index + 1 < count {
                    index as u32 + 1
                } else {
                    NONE
                },
            };
        }
        self.free = if count == 0 { NONE } else { 0 };
    }
}
