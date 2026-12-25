//! The per-note controller state of MIDI 2.0 (M2-104 section 7.4), as one pure
//! step.
//!
//! [`PerNoteState`] reads the per-note messages and returns the [`NoteEvent`]s
//! they mean: a note started, a controller's value for a note, a note's
//! controllers reset. It owns no voice and renders nothing, so an instrument
//! that allocates voices and a plugin host that addresses notes by id use the
//! one copy of the rules. A note's id is the caller's: any `Copy + Eq` type, and
//! the state never makes one up.
//!
//! - **State is per (Group, channel, Note Number)** (section 2.1.2: a Group's
//!   channels are separate from every other Group's). A Registered or
//!   Assignable Per-Note Controller, Polyphonic Pressure and Per-Note Pitch
//!   Bend are stored whether or not a note sounds, and the next Note On starts
//!   with them (section 7.4.15.2, Appendix C.3). A Note Number keeps
//!   [`NOTE_CONTROLS`] distinct controllers; past that the one set longest ago
//!   is forgotten.
//! - **Every started note has an id of its own**, the caller's
//!   ([`start`](PerNoteState::start)), so two notes on one number are told apart.
//!   The messages of a number address the notes started on it that have not been
//!   detached or [`end`](PerNoteState::end)ed: a Note Off does not end a note,
//!   so a tail still responds (section 7.4.5: after a Detach, all currently
//!   playing notes and previous notes stop responding, so before it they
//!   respond). A number keeps [`LIVE_NOTES`] notes, this crate's bound; past it
//!   the oldest goes, which is the oldest released and the oldest detached, since a
//!   Note Off and a Detach take notes oldest first. Only a note that goes before its Note
//!   Off is counted in [`losses`](PerNoteState::losses), since its Note Off can no
//!   longer find it; a released tail that goes is the bound working, for a caller
//!   that never [`end`](PerNoteState::end)s one.
//! - **A Note Off names no id** ([`note_off`](PerNoteState::note_off)): it is
//!   the oldest note of the Group, channel and number that has had none,
//!   detached or not. M2-104 does not say which of two notes on one number a
//!   Note Off ends; this order ends them in the order they were struck.
//! - **Per-Note Management** (section 7.4.5): Detach makes the notes of the
//!   number stop taking per-note values (they keep what they have; no event is
//!   sent, the next Note On has a new id); Reset clears the number's stored
//!   values, for future notes, and resets the notes not detached; with both,
//!   Detach runs first.
//! - **Attribute Pitch 7.9** on a Note On is that note's own Pitch, and is not
//!   stored (section 7.4.15.3).
//! - **A note has one sounding pitch, and it is handed out whole**
//!   ([`NoteControl::Pitch`]). Section 7.4.15 lists what sets a note's pitch:
//!   the Note Number is the default; Registered Per-Note Controller #3 and the
//!   Attribute Pitch override it, the attribute for its one note (Pitch Bend
//!   and Per-Note Pitch Bend act as offsets from Attribute #3: Pitch 7.9, and
//!   likewise from the pitch set by Registered Per-Note Controller #3: Pitch
//!   7.25). So the sounding pitch is the told pitch (the
//!   attribute, else the number's Pitch 7.25, else the key) plus the Per-Note
//!   Pitch Bend, the wheel's position over the channel's RPN 0/7 sensitivity
//!   (section 7.4.13: the range is from the current sounding pitch of a Note).
//!   It is sent when a note starts (after the values the number has, and
//!   only if it is not the key's: a note told nothing has the instrument's
//!   default) and whenever the told pitch, the bend or the
//!   sensitivity changes, whichever order they arrive in, and saturates at the
//!   ends of Q7.25's range. The channel's own Pitch Bend and Channel Tuning
//!   are not in it: they are the channel's, and the instrument applies them.
//!   A consumer with one tuning per note takes it as it is.
//! - Reset All Controllers does not reach it (Appendix B.2) but for Polyphonic
//!   Pressure, which RP-015 resets and Appendix B.2 does not list among the new
//!   per-note controllers it leaves: [`reset_pressure`](PerNoteState::reset_pressure)
//!   is the caller's to call. [`step`](PerNoteState::receive) reads no Control Change, Note On or Note Off.
//!
//! The state is sized in [`PerNoteState::new`], a few hundred KiB for each Group
//! (128 notes on 16 channels), and nothing allocates after it.

use alloc::vec;
use alloc::vec::Vec;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_units::{Bipolar, Losses, RoundFrom, Semitones};

use crate::Address;
use crate::function_block::GroupsSpanned;
use crate::midi2::{
    Attribute, BendValue, ChannelVoice, ControlValue, PerNoteManagement, Pitch,
    RegisteredPerNoteController,
};
use crate::reserved::MaybeReserved;

const CHANNELS: usize = 16;
const KEYS: usize = 128;

/// One semitone of a Q7.25 word.
const Q7_25_ONE: f64 = 33_554_432.0;

/// The data of RPN 00/07, Per-Note Pitch Bend Sensitivity, for a range of `range`: Q7.25
/// semitones (M2-104 section 7.4.13), stopping at either end of the word.
#[must_use]
pub fn sensitivity_data(range: Semitones) -> ControlValue {
    let word = libm::round(range.get() * Q7_25_ONE).clamp(0.0, f64::from(u32::MAX));
    ControlValue::new(word as u32)
}

/// The distinct per-note controllers one Note Number holds. M2-104 names 22
/// registered numbers and 256 assignable ones; a sender that drives more than
/// this many on one note loses the oldest.
pub const NOTE_CONTROLS: usize = 8;

/// The notes of one Note Number that are kept as responding to its per-note
/// controllers (this crate's bound: section 7.4.5 sets none). A fifth started
/// without an [`end`](PerNoteState::end) drops the oldest, which is the oldest
/// released and the oldest detached: a Note Off and a Detach take notes oldest
/// first.
pub const LIVE_NOTES: usize = 4;

/// The most events one call returns: a start's (the start, every stored
/// value and the sounding pitch), or a new sensitivity's (one pitch for each
/// of a channel's notes).
pub const MAX_EVENTS: usize = KEYS * LIVE_NOTES + NOTE_CONTROLS + 2;

/// A per-note controller and its value, as a note reads it (M2-104 section
/// 7.4). A controller never sent has no value: the note's own default stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteControl {
    /// The pitch the note sounds at (see the module docs): its told pitch
    /// (Registered Per-Note Controller #3, a Note On's Attribute Pitch 7.9, else
    /// its key's own) offset by the Per-Note Pitch Bend. Absolute, and without
    /// the channel's Pitch Bend. A note that hears no `Pitch` sounds at its
    /// key (a note started with nothing told and no bend is sent none); after
    /// a [`Reset`](NoteEvent::Reset) it is the key's again.
    Pitch(Pitch),
    /// Polyphonic Pressure.
    Pressure(ControlValue),
    /// Any other Registered Per-Note Controller (Appendix A).
    Registered(RegisteredPerNoteController, ControlValue),
    /// An Assignable Per-Note Controller's index and value.
    Assignable(u8, ControlValue),
}

/// What a message did to the per-note state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteEvent<Id> {
    /// A note started on `address` and `note`, with the caller's id. The
    /// values the number had follow as [`Control`](Self::Control)s, in the
    /// order they were told, then the note's sounding pitch if it is not its
    /// key's (the attribute's, the number's Pitch 7.25, and the stored bend).
    Started {
        /// The new note.
        id: Id,
        /// Its Group and channel.
        address: Address,
        /// Its Note Number.
        note: NoteNumber,
    },
    /// A controller of a note took a value: sent for each live note of the
    /// number (one not detached or ended).
    Control {
        /// The note.
        id: Id,
        /// The Note Number the note was started on: the key a [`NoteControl::Pitch`]
        /// is measured from.
        note: NoteNumber,
        /// The controller and its value.
        control: NoteControl,
    },
    /// A note's controllers return to their defaults (Per-Note Management
    /// Reset); the note keeps sounding. Its sounding pitch is its key's again
    /// and no [`NoteControl::Pitch`] follows: the consumer that took a pitch
    /// returns to the key with the rest.
    Reset {
        /// The note.
        id: Id,
    },
}

/// A controller of a note and the value it was last told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    /// Registered Per-Note Controller #3.
    Pitch(Pitch),
    /// Per-Note Pitch Bend.
    Bend(BendValue),
    Pressure(ControlValue),
    /// A Registered Per-Note Controller other than #3 (which is [`Told::Pitch`]).
    Registered(RegisteredPerNoteController, ControlValue),
    Assignable(u8, ControlValue),
}

impl Told {
    /// A Registered Per-Note Controller's value: #3 is the pitch, its word Q7.25.
    fn registered(controller: RegisteredPerNoteController, value: ControlValue) -> Self {
        match controller {
            RegisteredPerNoteController::Pitch7_25 => Self::Pitch(Pitch::from_q7_25(value.get())),
            controller => Self::Registered(controller, value),
        }
    }

    /// Whether both are values of one controller.
    fn same_controller(self, other: Self) -> bool {
        match (self, other) {
            (Self::Pitch(_), Self::Pitch(_))
            | (Self::Bend(_), Self::Bend(_))
            | (Self::Pressure(_), Self::Pressure(_)) => true,
            (Self::Registered(a, _), Self::Registered(b, _)) => a == b,
            (Self::Assignable(a, _), Self::Assignable(b, _)) => a == b,
            _ => false,
        }
    }

    /// What a note reads of it; the pitch and its bend are read through the
    /// sounding pitch, so they are none.
    fn control(self) -> Option<NoteControl> {
        match self {
            Self::Pitch(_) | Self::Bend(_) => None,
            Self::Pressure(v) => Some(NoteControl::Pressure(v)),
            Self::Registered(c, v) => Some(NoteControl::Registered(c, v)),
            Self::Assignable(i, v) => Some(NoteControl::Assignable(i, v)),
        }
    }
}

/// What a Note Number was last told, by controller, the most recent last.
#[derive(Debug, Clone, Copy)]
struct Values {
    len: usize,
    set: [Told; NOTE_CONTROLS],
}

impl Values {
    const NONE: Values = Values {
        len: 0,
        set: [Told::Pressure(ControlValue::MIN); NOTE_CONTROLS],
    };

    /// Records `told`, the most recent. The oldest goes if the table is full: whether one
    /// did.
    fn set(&mut self, told: Told) -> bool {
        if let Some(e) = self.set[..self.len]
            .iter_mut()
            .find(|e| e.same_controller(told))
        {
            *e = told;
            return false;
        }
        let full = self.len == NOTE_CONTROLS;
        if full {
            self.set.copy_within(1.., 0);
            self.len -= 1;
        }
        self.set[self.len] = told;
        self.len += 1;
        full
    }

    fn told(&self) -> &[Told] {
        &self.set[..self.len]
    }

    fn pitch(&self) -> Option<Pitch> {
        self.told().iter().find_map(|t| match t {
            Told::Pitch(p) => Some(*p),
            _ => None,
        })
    }

    fn bend(&self) -> Option<BendValue> {
        self.told().iter().find_map(|t| match t {
            Told::Bend(b) => Some(*b),
            _ => None,
        })
    }

    fn pressure(&self) -> Option<ControlValue> {
        self.told().iter().find_map(|t| match t {
            Told::Pressure(v) => Some(*v),
            _ => None,
        })
    }
}

/// A note of a number, with the pitch it was told (`None`: its key's).
#[derive(Debug, Clone, Copy)]
struct Entry<Id> {
    id: Id,
    told: Option<Pitch>,
    /// How far its key sounds from equal temperament: the caller's tuning.
    tuning: Semitones,
    /// The Per-Note Pitch Bend it sounds with, in semitones (`None`: never bent, or reset).
    bend: Option<Semitones>,
    /// It has had its Note Off.
    released: bool,
    /// A Detach: it takes no more per-note values.
    detached: bool,
}

/// The notes of a number, oldest first, the free places last.
#[derive(Debug, Clone, Copy)]
struct Live<Id> {
    notes: [Option<Entry<Id>>; LIVE_NOTES],
}

impl<Id: Copy + Eq> Live<Id> {
    const NONE: Self = Live {
        notes: [None; LIVE_NOTES],
    };

    /// The notes that still respond, oldest first.
    fn responding(&self) -> impl Iterator<Item = Id> + use<Id> {
        self.notes
            .into_iter()
            .flatten()
            .filter(|e| !e.detached)
            .map(|e| e.id)
    }

    fn responding_mut(&mut self) -> impl Iterator<Item = &mut Entry<Id>> {
        self.notes.iter_mut().flatten().filter(|e| !e.detached)
    }

    fn entry(&mut self, id: Id) -> Option<&mut Entry<Id>> {
        self.notes.iter_mut().flatten().find(|e| e.id == id)
    }

    /// Removes the note at `at`; the later ones move up.
    fn remove_at(&mut self, at: usize) {
        self.notes[at..].rotate_left(1);
        self.notes[LIVE_NOTES - 1] = None;
    }

    /// `id` is the newest. If the list is full the oldest goes: Note Offs and
    /// Detaches take notes oldest first, so it is the first released and the
    /// first detached. True when it had no Note Off yet, so a later Note Off
    /// cannot find it.
    fn push(&mut self, entry: Entry<Id>) -> bool {
        let mut lost = false;
        if self.notes.iter().all(Option::is_some) {
            lost = self.notes[0].is_some_and(|e| !e.released);
            self.remove_at(0);
        }
        if let Some(free) = self.notes.iter_mut().find(|e| e.is_none()) {
            *free = Some(entry);
        }
        lost
    }

    fn remove(&mut self, id: Id) {
        while let Some(at) = self
            .notes
            .iter()
            .position(|e| e.is_some_and(|e| e.id == id))
        {
            self.remove_at(at);
        }
    }

    /// The oldest note without a Note Off takes one.
    fn note_off(&mut self) -> Option<Id> {
        let entry = self.notes.iter_mut().flatten().find(|e| !e.released)?;
        entry.released = true;
        Some(entry.id)
    }

    fn detach(&mut self) {
        for entry in self.notes.iter_mut().flatten() {
            entry.detached = true;
        }
    }

    /// Every responding note is told `pitch`.
    fn tell_all(&mut self, pitch: Pitch) {
        for entry in self.responding_mut() {
            entry.told = Some(pitch);
        }
    }

    /// Every responding note forgets the pitch and the bend it was told.
    fn reset(&mut self) {
        for entry in self.responding_mut() {
            entry.told = None;
            entry.bend = None;
        }
    }
}

/// The pitch of a note of `key` before any bend, as a note number: the one it was `told`,
/// else its key moved by `tuning`. A told pitch stands for both: M2-104 sections 7.4.15.2
/// (Pitch 7.25) and 7.4.15.3 (Attribute Pitch 7.9) have it override what the MIDI Tuning
/// Standard set.
fn key_pitch(key: NoteNumber, told: Option<Pitch>, tuning: Semitones) -> Semitones {
    match told {
        Some(pitch) => pitch.to_semitones(),
        None => Semitones::new(f64::from(key.get()) + tuning.get()),
    }
}

/// How far the Per-Note Pitch Bend `bend` moves its note; a note never bent, not at all.
fn per_note_bend(bend: Option<Semitones>) -> Semitones {
    bend.unwrap_or(Semitones::new(0.0))
}

/// The pitch a note of `key` sounds at: its [`key_pitch`], offset by its [`per_note_bend`]
/// (M2-104 section 7.4.15), in Q7.25.
fn sounding(
    key: NoteNumber,
    told: Option<Pitch>,
    tuning: Semitones,
    bend: Option<Semitones>,
) -> Pitch {
    let sum = key_pitch(key, told, tuning).get() + per_note_bend(bend).get();
    Pitch::from_q7_25(0).offset_by(Semitones::new(sum))
}

/// The per-note state, over the caller's note id `Id`. See the module docs.
///
/// ```
/// use tutti_ump::function_block::GroupsSpanned;
/// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
/// use tutti_ump::midi2::Attribute;
/// use tutti_ump::per_note::{NoteEvent, PerNoteState};
/// use tutti_ump::{Address, Group};
/// use tutti_units::Semitones;
///
/// let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
/// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
/// let key = NoteNumber::new(60).unwrap();
/// let events = notes.start(address, key, Attribute::NoAttributeData, 7);
/// assert_eq!(events, [NoteEvent::Started { id: 7, address, note: key }]);
/// assert_eq!(notes.note_off(address, key), Some(7));
/// notes.end(address, key, 7);
/// ```
#[derive(Debug)]
pub struct PerNoteState<Id> {
    groups: usize,
    default_range: Semitones,
    /// `(group * 16 + channel) * 128 + note`.
    /// What each (Group, channel, Note Number) was told.
    values: Vec<Values>,
    /// The notes of each that respond. Parallel to `values`.
    live: Vec<Live<Id>>,
    /// Each channel's Per-Note Pitch Bend sensitivity, `group * 16 + channel`.
    ranges: Vec<Semitones>,
    /// What the full tables pushed out.
    losses: Losses,
    out: Vec<NoteEvent<Id>>,
}

impl<Id: Copy + Eq> Clone for PerNoteState<Id> {
    /// A copy with its event buffer as roomy as the original's: a derived
    /// clone would shrink it, and `step` must never grow it.
    fn clone(&self) -> Self {
        Self {
            groups: self.groups,
            default_range: self.default_range,
            values: self.values.clone(),
            live: self.live.clone(),
            ranges: self.ranges.clone(),
            losses: self.losses,
            out: Vec::with_capacity(self.out.capacity()),
        }
    }
}

impl<Id: Copy + Eq> PerNoteState<Id> {
    /// State for `groups` Groups, each channel's per-note bend sensitivity
    /// starting at `default_range` (section 7.4.13 gives no default).
    /// Allocates; nothing else does.
    #[must_use]
    pub fn new(groups: GroupsSpanned, default_range: Semitones) -> Self {
        let groups = usize::from(groups.get());
        Self {
            groups,
            default_range,
            values: vec![Values::NONE; groups * CHANNELS * KEYS],
            live: vec![Live::NONE; groups * CHANNELS * KEYS],
            ranges: vec![default_range; groups * CHANNELS],
            losses: Losses::ZERO,
            out: Vec::with_capacity(MAX_EVENTS),
        }
    }

    /// What was [evicted](Losses::evicted): a Note Number holds [`NOTE_CONTROLS`] controller
    /// values, and one more pushes the oldest out; it holds [`LIVE_NOTES`] notes, and one
    /// more that pushes out a note before its Note Off is counted (a released note that
    /// goes is not: its Note Off has been matched). Cumulative: [`clear`](Self::clear)
    /// keeps it.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.losses
    }

    /// Drops everything stored: the values, the notes (detached or not), and
    /// every sensitivity back to the default.
    pub fn clear(&mut self) {
        self.values.fill(Values::NONE);
        self.live.fill(Live::NONE);
        self.ranges.fill(self.default_range);
    }

    fn channel_index(&self, address: Address) -> Option<usize> {
        let group = address.group.index();
        (group < self.groups).then(|| group * CHANNELS + address.channel.index())
    }

    fn slot(&self, address: Address, note: NoteNumber) -> Option<usize> {
        Some(self.channel_index(address)? * KEYS + usize::from(note.get()))
    }

    /// Reads one channel voice message of `address`, and returns what it
    /// means; the slice is valid until the next call. The per-note controllers,
    /// Per-Note Management and RPN 0/7 are the state's. Every other message
    /// returns nothing: a Note On is the caller's to [`start`](Self::start),
    /// with its id, and a Note Off its to match ([`note_off`](Self::note_off)).
    pub fn receive(&mut self, address: Address, message: ChannelVoice) -> &[NoteEvent<Id>] {
        self.out.clear();
        match message {
            // A number Appendix A reserves means nothing to a receiver, so no
            // state is kept for it.
            ChannelVoice::RegisteredPerNoteController {
                controller: MaybeReserved::Reserved(_),
                ..
            } => {}
            ChannelVoice::RegisteredPerNoteController {
                note,
                controller: MaybeReserved::Value(controller),
                value,
            } => self.control(address, note, Told::registered(controller, value)),
            ChannelVoice::AssignablePerNoteController {
                note,
                controller,
                value,
            } => self.control(address, note, Told::Assignable(controller, value)),
            ChannelVoice::PerNotePitchBend { note, value } => {
                self.control(address, note, Told::Bend(value));
            }
            ChannelVoice::PolyPressure { note, value } => {
                self.control(address, note, Told::Pressure(value));
            }
            ChannelVoice::PerNoteManagement { note, management } => {
                self.management(address, note, management);
            }
            ChannelVoice::RegisteredController { controller, value }
                if controller == Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND =>
            {
                // Q7.25 semitones (M2-104 section 7.4.13), as a Pitch is.
                let range = Pitch::from_q7_25(value.get()).to_semitones();
                self.sensitivity(address, |_| range);
            }
            ChannelVoice::RelativeRegisteredController { controller, data }
                if controller == Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND =>
            {
                // A delta in the word's units (section 7.4.8), which stops at
                // either end of the word.
                self.sensitivity(address, |now| {
                    let word = sensitivity_data(now).saturating_add_signed(data);
                    Pitch::from_q7_25(word.get()).to_semitones()
                });
            }
            _ => {}
        }
        &self.out
    }

    /// Starts a note on `note` under the caller's `id`, the number's newest,
    /// and returns [`NoteEvent::Started`] and the values the number has (then
    /// the `attribute`'s pitch, if it has one, for this note alone). Called for
    /// a Note On, and by an instrument that moves a sounding voice to a key
    /// (legato) for the key it moves to. The note's key is in equal temperament;
    /// [`start_tuned`](Self::start_tuned) says otherwise.
    pub fn start(
        &mut self,
        address: Address,
        note: NoteNumber,
        attribute: Attribute,
        id: Id,
    ) -> &[NoteEvent<Id>] {
        self.start_tuned(address, note, attribute, Semitones::new(0.0), id)
    }

    /// [`start`](Self::start) for a note whose key sounds `tuning` from equal
    /// temperament (a tuning program or a Scale/Octave Tuning). A Per-Note Pitch
    /// Bend is an offset from that pitch (M2-104 section 7.4.15), so a
    /// [`NoteControl::Pitch`] of a bent note includes it; a told pitch replaces
    /// it.
    pub fn start_tuned(
        &mut self,
        address: Address,
        note: NoteNumber,
        attribute: Attribute,
        tuning: Semitones,
        id: Id,
    ) -> &[NoteEvent<Id>] {
        self.out.clear();
        let Some(at) = self.slot(address, note) else {
            return &self.out;
        };
        let values = self.values[at];
        // The attribute overrides what the number has, for this note alone.
        let told = attribute.pitch().or_else(|| values.pitch());
        let bend = self.bend_of(at, address);
        let evicted = self.live[at].push(Entry {
            id,
            told,
            tuning,
            bend,
            released: false,
            detached: false,
        });
        self.losses += Losses::evicted(u64::from(evicted));
        self.out.push(NoteEvent::Started { id, address, note });
        for control in values.told().iter().filter_map(|t| t.control()) {
            self.out.push(NoteEvent::Control { id, note, control });
        }
        // A note told nothing sounds at its tuned key, which is the
        // instrument's own default: no event.
        let now = sounding(note, told, tuning, bend);
        if now != sounding(note, None, tuning, None) {
            let control = NoteControl::Pitch(now);
            self.out.push(NoteEvent::Control { id, note, control });
        }
        &self.out
    }

    /// The tuning of note `id` of `note` on `address` became `tuning`. A note
    /// sounding a bent pitch is told its new one; a note with no bend, or told a
    /// pitch, needs no event: its instrument's own tuning, or the told pitch,
    /// stands.
    pub fn retune(
        &mut self,
        address: Address,
        note: NoteNumber,
        id: Id,
        tuning: Semitones,
    ) -> &[NoteEvent<Id>] {
        self.out.clear();
        let Some(at) = self.slot(address, note) else {
            return &self.out;
        };
        if let Some(entry) = self.live[at].entry(id)
            && entry.tuning != tuning
        {
            entry.tuning = tuning;
            if entry.told.is_none() && entry.bend.is_some() {
                let control = NoteControl::Pitch(sounding(note, None, tuning, entry.bend));
                self.out.push(NoteEvent::Control { id, note, control });
            }
        }
        &self.out
    }

    /// The note a Note Off of `note` on `address` is for: the oldest of the
    /// number that has had none, or `None` if there is none. It stays, and
    /// responds, until [`end`](Self::end).
    pub fn note_off(&mut self, address: Address, note: NoteNumber) -> Option<Id> {
        let at = self.slot(address, note)?;
        self.live[at].note_off()
    }

    /// The number's stored Per-Note Pitch Bend over the channel's sensitivity.
    fn bend_of(&self, at: usize, address: Address) -> Option<Semitones> {
        let range = self
            .channel_index(address)
            .map_or(self.default_range, |c| self.ranges[c]);
        self.values[at]
            .bend()
            .map(|v| range * Bipolar::round_from(v).get())
    }

    /// The Note Number of slot `at`.
    fn key(at: usize) -> NoteNumber {
        u8::try_from(at % KEYS)
            .ok()
            .and_then(NoteNumber::new)
            .unwrap_or(NoteNumber::MAX)
    }

    /// A controller arrives: it becomes the number's stored value and moves
    /// every live note of the number.
    fn control(&mut self, address: Address, note: NoteNumber, told: Told) {
        let Some(at) = self.slot(address, note) else {
            return;
        };
        let evicted = self.values[at].set(told);
        self.losses += Losses::evicted(u64::from(evicted));
        match told {
            Told::Pitch(pitch) => self.live[at].tell_all(pitch),
            Told::Bend(_) => {}
            _ => {
                let Some(control) = told.control() else {
                    return;
                };
                for id in self.live[at].responding() {
                    self.out.push(NoteEvent::Control { id, note, control });
                }
                return;
            }
        }
        self.sound_all(at, address);
    }

    /// Each live note of slot `at` is told its sounding pitch.
    fn sound_all(&mut self, at: usize, address: Address) {
        let note = Self::key(at);
        let bend = self.bend_of(at, address);
        for entry in self.live[at].responding_mut() {
            entry.bend = bend;
            let control = NoteControl::Pitch(sounding(note, entry.told, entry.tuning, bend));
            let id = entry.id;
            self.out.push(NoteEvent::Control { id, note, control });
        }
    }

    fn management(&mut self, address: Address, note: NoteNumber, management: PerNoteManagement) {
        let Some(at) = self.slot(address, note) else {
            return;
        };
        if management.detaches() {
            self.live[at].detach();
        }
        if management.resets() {
            self.values[at] = Values::NONE;
            self.live[at].reset();
            for id in self.live[at].responding() {
                self.out.push(NoteEvent::Reset { id });
            }
        }
    }

    /// The channel's sensitivity becomes `change` of what it is.
    fn sensitivity(&mut self, address: Address, change: impl FnOnce(Semitones) -> Semitones) {
        let Some(c) = self.channel_index(address) else {
            return;
        };
        self.ranges[c] = change(self.ranges[c]);
        for at in c * KEYS..(c + 1) * KEYS {
            if self.values[at].bend().is_some() {
                self.sound_all(at, address);
            }
        }
    }

    /// Reset All Controllers' reset of polyphonic pressure for all notes to 0
    /// (RP-015) on `address`'s channel: every Note Number whose stored Polyphonic
    /// Pressure is not 0 takes 0, and its live notes are told. The other
    /// per-note controllers are left (M2-104 Appendix B.2). The slice is valid
    /// until the next call.
    pub fn reset_pressure(&mut self, address: Address) -> &[NoteEvent<Id>] {
        self.out.clear();
        let Some(c) = self.channel_index(address) else {
            return &self.out;
        };
        for (key, number) in (0..).map_while(NoteNumber::new).enumerate() {
            let at = c * KEYS + key;
            if self.values[at]
                .pressure()
                .is_some_and(|v| v != ControlValue::MIN)
            {
                self.control(address, number, Told::Pressure(ControlValue::MIN));
            }
        }
        &self.out
    }

    /// The note `id` of `note` on `address` has fully ended (its voice was
    /// freed, the plugin said its note ended): its number no longer moves it,
    /// and no Note Off is matched to it. A Note Off does not end a note, since
    /// its tail still responds.
    pub fn end(&mut self, address: Address, note: NoteNumber, id: Id) {
        if let Some(at) = self.slot(address, note) {
            self.live[at].remove(id);
        }
    }
}

/// What the channel note receiver (the `receiver` feature) asks of the state by a note's id:
/// its receiver knows a strike by its id where a caller of the public functions knows its
/// number too.
#[cfg(feature = "receiver")]
impl<Id: Copy + Eq> PerNoteState<Id> {
    /// The Per-Note Pitch Bend sensitivity of each channel of the first Group.
    pub(crate) fn sensitivities(&self) -> [Semitones; CHANNELS] {
        core::array::from_fn(|channel| self.ranges[channel])
    }

    /// [`clear`](Self::clear), then the first Group's channels take `sensitivities`.
    pub(crate) fn restore(&mut self, sensitivities: [Semitones; CHANNELS]) {
        self.clear();
        self.ranges[..CHANNELS].copy_from_slice(&sensitivities);
    }

    /// Drops what is stored of one channel: its values, its notes and its sensitivity back to
    /// the default.
    pub(crate) fn clear_channel(&mut self, address: Address) {
        let Some(channel) = self.channel_index(address) else {
            return;
        };
        self.channel_slots(address).fill(Live::NONE);
        self.values[channel * KEYS..(channel + 1) * KEYS].fill(Values::NONE);
        self.ranges[channel] = self.default_range;
    }

    /// The numbers of `address`'s channel, or none for a Group the state is not sized for.
    fn channel_slots(&mut self, address: Address) -> &mut [Live<Id>] {
        match self.channel_index(address) {
            Some(c) => &mut self.live[c * KEYS..(c + 1) * KEYS],
            None => &mut [],
        }
    }

    /// The Note Number note `id` of `address` was started on.
    pub(crate) fn note_number(&self, address: Address, id: Id) -> Option<NoteNumber> {
        let c = self.channel_index(address)?;
        (c * KEYS..(c + 1) * KEYS)
            .find(|&at| self.live[at].notes.iter().flatten().any(|e| e.id == id))
            .map(Self::key)
    }

    /// The pitch note `id` of `note` on `address` sounds at, without the channel's Pitch Bend
    /// and Channel Tuning.
    pub(crate) fn pitch(&self, address: Address, note: NoteNumber, id: Id) -> Option<Pitch> {
        let e = self.entry(address, note, id)?;
        Some(sounding(note, e.told, e.tuning, e.bend))
    }

    /// The [`key_pitch`] of note `id`.
    pub(crate) fn key_pitch(
        &self,
        address: Address,
        note: NoteNumber,
        id: Id,
    ) -> Option<Semitones> {
        let e = self.entry(address, note, id)?;
        Some(key_pitch(note, e.told, e.tuning))
    }

    /// The [`per_note_bend`] of note `id`.
    pub(crate) fn per_note_bend(
        &self,
        address: Address,
        note: NoteNumber,
        id: Id,
    ) -> Option<Semitones> {
        let e = self.entry(address, note, id)?;
        Some(per_note_bend(e.bend))
    }

    fn entry(&self, address: Address, note: NoteNumber, id: Id) -> Option<&Entry<Id>> {
        let at = self.slot(address, note)?;
        self.live[at].notes.iter().flatten().find(|e| e.id == id)
    }

    /// Every note of `address`'s channel that `is_down` does not answer for has had its Note
    /// Off.
    pub(crate) fn release_unless(&mut self, address: Address, is_down: impl Fn(Id) -> bool) {
        for live in self.channel_slots(address) {
            for entry in live.notes.iter_mut().flatten() {
                entry.released |= !is_down(entry.id);
            }
        }
    }

    /// Note `id` of `address` has had its Note Off.
    pub(crate) fn release(&mut self, address: Address, id: Id) {
        for live in self.channel_slots(address) {
            if let Some(entry) = live.entry(id) {
                entry.released = true;
            }
        }
    }

    /// Every note of `address`'s channel has ended. The values stay.
    pub(crate) fn end_channel(&mut self, address: Address) {
        self.channel_slots(address).fill(Live::NONE);
    }

    /// Every note has ended. The values and the sensitivities stay.
    pub(crate) fn end_all(&mut self) {
        self.live.fill(Live::NONE);
    }
}

#[cfg(test)]
mod tests;
