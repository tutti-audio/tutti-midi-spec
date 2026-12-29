//! The notes of the Note Numbers that have some, in room made once.

use alloc::boxed::Box;
use alloc::vec;
use core::hash::Hash;

use super::{Dropped, Entry, LIVE_NOTES, Live};

/// The index that says no place.
const NO_PLACE: u16 = u16::MAX;

/// The notes of one Note Number, or a free place.
#[derive(Clone, Debug)]
struct Place<Id> {
    live: Live<Id>,
    /// The number these are notes of, numbered as in [`LiveNotes::index`].
    at: usize,
    /// The count of [`LiveNotes::changes`] at the last start or Note Off here.
    changed: u64,
    /// The free place after this one, while this one is free.
    next_free: u16,
}

/// The notes of each Note Number that has some. A number with none takes two bytes.
///
/// A number is `(group * 16 + channel) * 128 + note`.
#[derive(Clone, Debug)]
pub(super) struct LiveNotes<Id> {
    /// The place of each number, or [`NO_PLACE`].
    index: Box<[u16]>,
    places: Box<[Place<Id>]>,
    /// For each place with notes, where it stands in the order of dropping, the lowest first:
    /// whether a note is down, then when it last had a start or a Note Off. Apart from
    /// `places`, so that the search reads eight bytes for each.
    ranks: Box<[u64]>,
    first_free: u16,
    /// How many starts and Note Offs there have been.
    changes: u64,
}

impl<Id: Copy + Eq + Hash> LiveNotes<Id> {
    /// Room for `notes` notes at once among `numbers` Note Numbers, wherever they fall.
    /// Allocates.
    pub(super) fn new(numbers: usize, notes: usize) -> Self {
        // Each note is on one number, so this many places hold them all.
        let count = notes.min(numbers).min(usize::from(NO_PLACE));
        let place = Place {
            live: Live::NONE,
            at: 0,
            changed: 0,
            next_free: NO_PLACE,
        };
        let mut new = Self {
            index: vec![NO_PLACE; numbers].into_boxed_slice(),
            places: vec![place; count].into_boxed_slice(),
            ranks: vec![0; count].into_boxed_slice(),
            first_free: NO_PLACE,
            changes: 0,
        };
        new.clear();
        new
    }

    /// The most notes there can be: [`LIVE_NOTES`] in each place.
    pub(super) fn note_capacity(&self) -> usize {
        self.places.len() * LIVE_NOTES
    }

    fn place(&self, at: usize) -> Option<&Place<Id>> {
        self.places.get(usize::from(*self.index.get(at)?))
    }

    fn place_mut(&mut self, at: usize) -> Option<&mut Place<Id>> {
        self.places.get_mut(usize::from(*self.index.get(at)?))
    }

    /// Puts the place `index` where its notes stand now.
    fn rank(&mut self, index: u16) {
        let index = usize::from(index);
        if let (Some(place), Some(rank)) = (self.places.get(index), self.ranks.get_mut(index)) {
            *rank = u64::from(place.live.has_notes_down()) << 63 | place.changed;
        }
    }

    /// The notes of `at`, `None` where it has none.
    pub(super) fn get(&self, at: usize) -> Option<&Live<Id>> {
        self.place(at).map(|place| &place.live)
    }

    /// The notes of `at`, `None` where it has none.
    pub(super) fn get_mut(&mut self, at: usize) -> Option<&mut Live<Id>> {
        self.place_mut(at).map(|place| &mut place.live)
    }

    /// The number whose notes must be dropped before a note of `at` can start, where `at` has no
    /// place and every place is taken.
    ///
    /// It is one with no note down, if there is one. Among those, and else among all, it is the
    /// one whose last start or Note Off is longest ago. This reads the rank of every place once.
    pub(super) fn number_to_drop(&self, at: usize) -> Option<usize> {
        if at >= self.index.len() || self.get(at).is_some() || self.first_free != NO_PLACE {
            return None;
        }
        let (place, _) = self
            .places
            .iter()
            .zip(&self.ranks)
            .min_by_key(|&(_, &rank)| rank)?;
        Some(place.at)
    }

    /// Makes `entry` the newest note of `at`, and returns the note that made room for it among
    /// those of `at`. Where `at` has no place and none is free, nothing is kept.
    pub(super) fn push(&mut self, at: usize, entry: Entry<Id>) -> Option<Dropped<Id>> {
        let index = self.index.get_mut(at)?;
        if *index == NO_PLACE {
            let free = self.places.get(usize::from(self.first_free))?;
            *index = self.first_free;
            self.first_free = free.next_free;
        }
        let index = *index;
        let place = self.places.get_mut(usize::from(index))?;
        self.changes += 1;
        place.at = at;
        place.changed = self.changes;
        let dropped = place.live.push(entry);
        self.rank(index);
        dropped
    }

    /// Gives a Note Off to each note of `at` that is down and that `which` accepts, and tells
    /// `tell` of each.
    pub(super) fn release(
        &mut self,
        at: usize,
        which: impl Fn(Id) -> bool,
        mut tell: impl FnMut(Id),
    ) {
        let Some(&index) = self.index.get(at) else {
            return;
        };
        let Some(place) = self.places.get_mut(usize::from(index)) else {
            return;
        };
        for entry in place.live.notes.iter_mut().flatten() {
            if !entry.released && which(entry.id) {
                entry.released = true;
                self.changes += 1;
                place.changed = self.changes;
                tell(entry.id);
            }
        }
        self.rank(index);
    }

    /// Gives a Note Off to the oldest note of `at` that has had none, and returns its id.
    pub(super) fn take_note_off(&mut self, at: usize) -> Option<Id> {
        let index = *self.index.get(at)?;
        let place = self.places.get_mut(usize::from(index))?;
        let id = place.live.take_note_off()?;
        self.changes += 1;
        place.changed = self.changes;
        self.rank(index);
        Some(id)
    }

    /// To call after notes of `at` were taken out: gives back its place if none is left.
    pub(super) fn notes_removed(&mut self, at: usize) {
        let Some(&index) = self.index.get(at) else {
            return;
        };
        let Some(place) = self.places.get_mut(usize::from(index)) else {
            return;
        };
        if place.live.notes[0].is_none() {
            place.next_free = self.first_free;
            self.first_free = index;
            self.index[at] = NO_PLACE;
        } else {
            self.rank(index);
        }
    }

    /// The notes of each number that has some, in no particular order, and the empty places.
    pub(super) fn iter(&self) -> impl Iterator<Item = &Live<Id>> {
        self.places.iter().map(|place| &place.live)
    }

    /// Takes out every note. Allocates nothing.
    pub(super) fn clear(&mut self) {
        self.index.fill(NO_PLACE);
        self.first_free = NO_PLACE;
        for (index, place) in (0..NO_PLACE).zip(&mut self.places) {
            place.live = Live::NONE;
            place.next_free = self.first_free;
            self.first_free = index;
        }
    }
}
