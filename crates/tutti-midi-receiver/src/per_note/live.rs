//! The notes of the Note Numbers that have some, in room made once.

use alloc::boxed::Box;
use alloc::vec;
use core::hash::Hash;

use super::{Dropped, Entry, Hold, LIVE_NOTES, Live};

/// The index that says no slot.
const NO_SLOT: u16 = u16::MAX;

/// Added to the rank of a number with a key down or a note a pedal keeps. It is more than
/// [`LiveNotes::changes`] ever counts, so every such number ranks above every other.
const SUSTAINED_OR_DOWN: u64 = u64::MAX / 2;

/// The notes of one Note Number, or a free slot.
#[derive(Clone, Debug)]
struct NoteSlot<Id> {
    live: Live<Id>,
    /// The number these are notes of, numbered as in [`LiveNotes::index`].
    at: u16,
    /// The free slot after this one, while this one is free.
    next_free: u16,
}

/// The notes of each Note Number that has some. A number with none takes two bytes.
///
/// A number is `(group * 16 + channel) * 128 + note`.
#[derive(Clone, Debug)]
pub(super) struct LiveNotes<Id> {
    /// The slot of each number, or [`NO_SLOT`].
    index: Box<[u16]>,
    slots: Box<[NoteSlot<Id>]>,
    /// For each slot with notes, where it stands in the order of dropping, the lowest first:
    /// the count of [`changes`](Self::changes) when it last had a start or a note let go, plus
    /// [`SUSTAINED_OR_DOWN`]. Apart from `slots`, so that the search reads eight bytes for
    /// each. Empty where every number has a slot: none is ever dropped then.
    ranks: Box<[u64]>,
    first_free: u16,
    /// How many starts and notes let go there have been.
    changes: u64,
}

impl<Id: Copy + Eq + Hash> LiveNotes<Id> {
    /// Room for `notes` notes at once among `numbers` Note Numbers, wherever they fall.
    /// Allocates.
    pub(super) fn new(numbers: usize, notes: usize) -> Self {
        // Each note is on one number, so this many slots hold them all.
        let count = notes.min(numbers).min(usize::from(NO_SLOT));
        let slot = NoteSlot {
            live: Live::NONE,
            at: 0,
            next_free: NO_SLOT,
        };
        let ranked = if count < numbers { count } else { 0 };
        let mut new = Self {
            index: vec![NO_SLOT; numbers].into_boxed_slice(),
            slots: vec![slot; count].into_boxed_slice(),
            ranks: vec![0; ranked].into_boxed_slice(),
            first_free: NO_SLOT,
            changes: 0,
        };
        new.clear();
        new
    }

    /// The most notes there can be: [`LIVE_NOTES`] in each slot.
    pub(super) fn note_capacity(&self) -> usize {
        self.slots.len() * LIVE_NOTES
    }

    fn slot(&self, at: usize) -> Option<&NoteSlot<Id>> {
        self.slots.get(usize::from(*self.index.get(at)?))
    }

    fn slot_mut(&mut self, at: usize) -> Option<&mut NoteSlot<Id>> {
        self.slots.get_mut(usize::from(*self.index.get(at)?))
    }

    /// Ranks the slot `index` by its notes as they are; with `renewed`, as the latest to
    /// change.
    fn rank(&mut self, index: u16, renewed: bool) {
        let index = usize::from(index);
        if let (Some(slot), Some(rank)) = (self.slots.get(index), self.ranks.get_mut(index)) {
            let changed = if renewed {
                self.changes
            } else {
                *rank % SUSTAINED_OR_DOWN
            };
            *rank = if slot.live.has_notes_sustained_or_down() {
                SUSTAINED_OR_DOWN + changed
            } else {
                changed
            };
        }
    }

    /// The notes of `at`, `None` where it has none.
    pub(super) fn get(&self, at: usize) -> Option<&Live<Id>> {
        self.slot(at).map(|slot| &slot.live)
    }

    /// The notes of `at`, `None` where it has none.
    pub(super) fn get_mut(&mut self, at: usize) -> Option<&mut Live<Id>> {
        self.slot_mut(at).map(|slot| &mut slot.live)
    }

    /// The number whose notes must be dropped before a note of `at` can start, where `at` has no
    /// slot and every slot is taken.
    ///
    /// It is one whose notes are all let go, if there is one. Among those, and else among all, it
    /// is the one whose last start or note let go is longest ago. This reads the rank of every
    /// slot once.
    pub(super) fn number_to_drop(&self, at: usize) -> Option<usize> {
        if at >= self.index.len() || self.get(at).is_some() || self.first_free != NO_SLOT {
            return None;
        }
        let (slot, _) = self
            .slots
            .iter()
            .zip(&self.ranks)
            .min_by_key(|&(_, &rank)| rank)?;
        Some(usize::from(slot.at))
    }

    /// Makes `entry` the newest note of `at`, and returns the note that made room for it among
    /// those of `at`. Where `at` has no slot and none is free, nothing is kept.
    pub(super) fn push(&mut self, at: usize, entry: Entry<Id>) -> Option<Dropped<Id>> {
        let number = u16::try_from(at).ok()?;
        let index = self.index.get_mut(at)?;
        if *index == NO_SLOT {
            let free = self.slots.get(usize::from(self.first_free))?;
            *index = self.first_free;
            self.first_free = free.next_free;
        }
        let index = *index;
        let slot = self.slots.get_mut(usize::from(index))?;
        slot.at = number;
        let dropped = slot.live.push(entry);
        self.changes += 1;
        self.rank(index, true);
        dropped
    }

    /// Gives the hold `to` to each note of `at` that `which` accepts, and tells `tell` of each.
    pub(super) fn set_hold(
        &mut self,
        at: usize,
        which: impl Fn(&Entry<Id>) -> bool,
        to: Hold,
        mut tell: impl FnMut(Id),
    ) {
        let Some(&index) = self.index.get(at) else {
            return;
        };
        let Some(slot) = self.slots.get_mut(usize::from(index)) else {
            return;
        };
        let mut moved = false;
        for entry in slot.live.notes.iter_mut().flatten() {
            if which(entry) {
                entry.hold = to;
                moved = true;
                tell(entry.id);
            }
        }
        if moved {
            let let_go = to == Hold::LetGo;
            self.changes += u64::from(let_go);
            self.rank(index, let_go);
        }
    }

    /// Gives a Note Off to the oldest note of `at` that has had none, whose hold becomes `to`, and
    /// returns its id.
    pub(super) fn take_note_off(&mut self, at: usize, to: Hold) -> Option<Id> {
        let index = *self.index.get(at)?;
        let slot = self.slots.get_mut(usize::from(index))?;
        let id = slot.live.take_note_off(to)?;
        let let_go = to == Hold::LetGo;
        self.changes += u64::from(let_go);
        self.rank(index, let_go);
        Some(id)
    }

    /// To call after notes of `at` were taken out: gives back its slot if none is left.
    pub(super) fn notes_removed(&mut self, at: usize) {
        let Some(&index) = self.index.get(at) else {
            return;
        };
        let Some(slot) = self.slots.get_mut(usize::from(index)) else {
            return;
        };
        if slot.live.notes[0].is_none() {
            slot.next_free = self.first_free;
            self.first_free = index;
            self.index[at] = NO_SLOT;
        } else {
            self.rank(index, false);
        }
    }

    /// The notes of each number that has some, in no particular order, and the empty slots.
    pub(super) fn iter(&self) -> impl Iterator<Item = &Live<Id>> {
        self.slots.iter().map(|slot| &slot.live)
    }

    /// Takes out every note. Allocates nothing.
    pub(super) fn clear(&mut self) {
        self.index.fill(NO_SLOT);
        self.first_free = NO_SLOT;
        for (index, slot) in (0..NO_SLOT).zip(&mut self.slots) {
            slot.live = Live::NONE;
            slot.next_free = self.first_free;
            self.first_free = index;
        }
    }
}
