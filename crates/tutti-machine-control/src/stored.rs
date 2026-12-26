//! Procedures and events: commands the device keeps and runs later (RP-013 pp.34 to 38 and 71).

use alloc::vec::Vec;

use tutti_universal_sysex::machine_control::{
    Command, EventDirection, EventFlags, EventResponse, Position, ProcedureResponse, Selection,
    Sequence, Slot, TriggerSource,
};

/// A procedure: commands kept under a name.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Procedure {
    pub(crate) name: Slot,
    pub(crate) commands: Sequence<Command>,
}

impl Procedure {
    pub(crate) fn response(&self) -> ProcedureResponse {
        ProcedureResponse::Procedure {
            procedure: self.name,
            commands: self.commands,
        }
    }
}

/// An event: one command run when a stream of time code reaches a time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Event {
    pub(crate) name: Slot,
    pub(crate) flags: EventFlags,
    pub(crate) source: TriggerSource,
    /// The trigger time, copied from its register when the event was defined (p.37).
    pub(crate) time: Position,
    pub(crate) command: Sequence<Command>,
}

impl Event {
    pub(crate) fn response(&self) -> EventResponse {
        EventResponse::Event {
            event: self.name,
            flags: self.flags,
            trigger_source: self.source,
            time: self.time,
            command: self.command,
        }
    }

    /// Whether a stream that went from `from` to `to`, in hundredths of a frame of a day of
    /// `day`, reaches the trigger time. `playing` says it got there at play speed.
    pub(crate) fn is_reached(&self, from: i64, to: i64, day: i64, playing: bool) -> bool {
        // The short way round the day.
        let ahead = (to - from).rem_euclid(day);
        let moved = if ahead > day / 2 { ahead - day } else { ahead };
        let time = self.time.to_hundredths();
        let (passed, direction) = if moved > 0 {
            let reached = (time - from).rem_euclid(day);
            (reached != 0 && reached <= moved, EventDirection::Forward)
        } else {
            let reached = (from - time).rem_euclid(day);
            (reached != 0 && reached <= -moved, EventDirection::Reverse)
        };
        passed
            && (self.flags.direction == EventDirection::Either || self.flags.direction == direction)
            && (self.flags.all_speeds || playing)
    }
}

/// What is kept under a name.
pub(crate) trait Named: Copy {
    fn name(&self) -> Slot;
}

impl Named for Procedure {
    fn name(&self) -> Slot {
        self.name
    }
}

impl Named for Event {
    fn name(&self) -> Slot {
        self.name
    }
}

/// The procedures or the events, at most as many as the device has room for, and which of them
/// the response field reads back.
#[derive(Debug)]
pub(crate) struct Store<T> {
    items: Vec<T>,
    capacity: usize,
    /// What the last SET chose.
    pub(crate) chosen: Option<Selection>,
}

impl<T: Named> Store<T> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            items: Vec::with_capacity(capacity),
            capacity,
            chosen: None,
        }
    }

    pub(crate) fn items(&self) -> &[T] {
        &self.items
    }

    pub(crate) fn get(&self, name: Slot) -> Option<&T> {
        self.items.iter().find(|item| item.name() == name)
    }

    /// Stores `item` in place of one of its name. Returns `false` if there is no room.
    pub(crate) fn define(&mut self, item: T) -> bool {
        self.remove(item.name());
        let room = self.items.len() < self.capacity;
        if room {
            self.items.push(item);
        }
        room
    }

    /// Returns `false` if nothing had the name.
    pub(crate) fn remove(&mut self, name: Slot) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.name() != name);
        self.items.len() != before
    }

    /// The item at `place` of those the response field reads back.
    pub(crate) fn chosen_at(&self, place: usize) -> Option<&T> {
        match self.chosen? {
            Selection::All => self.items.get(place),
            Selection::One(name) => self.get(name).filter(|_| place == 0),
        }
    }

    /// Whether `selection` names something: all of them always does.
    pub(crate) fn has(&self, selection: Selection) -> bool {
        match selection {
            Selection::All => true,
            Selection::One(name) => self.get(name).is_some(),
        }
    }

    pub(crate) fn delete(&mut self, selection: Selection) {
        match selection {
            Selection::All => self.items.clear(),
            Selection::One(name) => {
                self.remove(name);
            }
        }
    }

    /// Keeps the items `keep` says to.
    pub(crate) fn retain(&mut self, keep: impl FnMut(&T) -> bool) {
        self.items.retain(keep);
    }
}
