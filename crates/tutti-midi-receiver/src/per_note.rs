use alloc::vec;
use alloc::vec::Vec;
use core::num::NonZeroUsize;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_units::{Bipolar, Losses, Normalized, RoundFrom, Semitones, Unit};

use tutti_ump::Address;
use tutti_ump::function_block::GroupsSpanned;
use tutti_ump::midi2::{
    Attribute, BendValue, ChannelVoice, ControlValue, PerNoteManagement, Pitch,
    RegisteredPerNoteController,
};
use tutti_ump::reserved::MaybeReserved;

use crate::pool::ValuePool;

use ids::Ids;

mod ids;

const CHANNELS: usize = 16;
const KEYS: usize = 128;

/// One semitone of a Q7.25 word.
const Q7_25_ONE: f64 = 33_554_432.0;

/// Returns the value that sets the Per-Note Pitch Bend Sensitivity to `range` (RPN 00/07).
///
/// The range is how far a full bend of one note moves it. The value is Q7.25 semitones (M2-104
/// section 7.4.13), stopping at either end of the 32 bits.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::sensitivity_data;
/// use tutti_ump::tutti_units::Semitones;
///
/// assert_eq!(sensitivity_data(Semitones::new(48.0)).get(), 48 << 25);
/// ```
#[must_use]
pub fn sensitivity_data(range: Semitones) -> ControlValue {
    let word = libm::round(range.get() * Q7_25_ONE).clamp(0.0, f64::from(u32::MAX));
    ControlValue::new(word as u32)
}

/// The range an RPN 7 word says, the inverse of [`sensitivity_data`].
pub(crate) fn sensitivity_range(word: ControlValue) -> Semitones {
    Semitones::new(f64::from(word.get()) / Q7_25_ONE)
}

/// How many per-note values a [`PerNoteState`] has room for, between all its Note Numbers.
///
/// A value is one controller of one Note Number: its Poly Pressure, its Per-Note Pitch Bend, or a
/// Registered or Assignable Per-Note Controller. Any number may have all of them; together they
/// are at most this many. It is not a count of values per note: every per-note value a sender
/// sends takes room, also one the caller has no use for, and the Groups a state spans share the
/// one room.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::PerNoteCapacity;
///
/// assert_eq!(PerNoteCapacity::DEFAULT.get(), 16_384);
/// assert_eq!(PerNoteCapacity::new(0), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "at least 1", valid = |raw| raw >= 1))]
pub struct PerNoteCapacity(u16);

impl PerNoteCapacity {
    /// 16 384 values: eight for each of the 2 048 Note Numbers of a Group.
    pub const DEFAULT: Self = Self::new(16_384).unwrap();
}

/// The number of notes of one note number that can still react to per-note messages.
///
/// This is the crate's bound, since section 7.4.5 sets none. A fifth started without an
/// [`end`](PerNoteState::end) drops the oldest. A Note Off and a Detach take notes oldest first,
/// so a released or detached note goes before any other.
pub const LIVE_NOTES: usize = 4;

/// The registered per-note controllers Appendix A defines besides #3, the pitch.
const OTHER_REGISTERED: usize = RegisteredPerNoteController::ALL.len() - 1;

/// The values a note can be told: its pitch, its Poly Pressure, the other registered controllers
/// and the 256 assignable ones.
const NOTE_VALUES: usize = 2 + OTHER_REGISTERED + 256;

/// The most events one call can return.
///
/// It is the larger of a Per-Note Management Reset of [`LIVE_NOTES`] notes that had every value,
/// and two events for each note of a channel, as a pressure taken away and the pitch that goes
/// with it.
pub const MAX_EVENTS: usize = event_capacity(KEYS, NOTE_VALUES);

/// The most events one call can return from a state with room for `notes` notes at once
/// ([`PerNoteState::with_notes`]) and `values` values.
const fn event_capacity(notes: usize, values: usize) -> usize {
    // A note can have the pitch of its Note On beside the values its number stores.
    let told = if values < NOTE_VALUES {
        values + 1
    } else {
        NOTE_VALUES
    };
    // The notes of a channel are on at most this many numbers.
    let numbers = if notes < KEYS { notes } else { KEYS };
    let reset = LIVE_NOTES * told;
    let channel = 2 * numbers * LIVE_NOTES;
    if reset > channel { reset } else { channel }
}

/// A per-note knob and its value, as a note reads it (M2-104 section 7.4).
///
/// A knob that was never sent has no value, and the note's own default stands.
///
/// # Order
///
/// Where one note is told of several of its values at once, at its start and at a Reset, they
/// come in one order: the pitch, the pressure, the registered controllers by number, then the
/// assignable ones by number.
///
/// # Examples
///
/// Pressing harder on a pressed key is a [`Pressure`](Self::Pressure):
///
/// ```
/// # use tutti_ump::function_block::GroupsSpanned;
/// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
/// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
/// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
/// # use tutti_ump::tutti_units::Semitones;
/// # use tutti_ump::Address;
/// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
/// # let address = Address::from(MidiChannel::MIN);
/// # let note = NoteNumber::new(60).unwrap();
/// notes.start(address, note, Attribute::NoAttributeData, 1);
/// let harder = ChannelVoice::PolyPressure { note, value: ControlValue::MAX };
/// let control = NoteControl::Pressure(ControlValue::MAX);
/// assert_eq!(notes.receive(address, harder), [NoteEvent::Control { id: 1, note, control }]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteControl {
    /// The note's own pitch, in the two parts that are the note's: it does not include what
    /// its channel adds (see [`NotePitch`](crate::NotePitch)).
    ///
    /// See [`PerNoteState`] for how it is worked out. A note that is sent no `Pitch` sounds at its
    /// key, and once it is [`Cleared`](NoteEvent::Cleared) it is its key's again.
    Pitch {
        /// Where the note sounds before any bend:
        /// [`NotePitch::key`](crate::NotePitch::key).
        key: Semitones,
        /// Its Per-Note Pitch Bend: [`NotePitch::per_note_bend`](crate::NotePitch::per_note_bend).
        per_note_bend: Semitones,
    },
    /// How hard this key is pressed.
    Pressure(ControlValue),
    /// Any other knob of the standard list (M2-104 Appendix A).
    Registered(RegisteredPerNoteController, ControlValue),
    /// A knob whose meaning the device chooses: its number and value.
    Assignable(u8, ControlValue),
}

/// Something that happened to one note, as reported by [`PerNoteState`].
///
/// `Id` is your own name for a note, any `Copy + Eq` type. The state never makes one up.
///
/// # Examples
///
/// A stored bend follows a new note as a pitch:
///
/// ```
/// # use tutti_ump::function_block::GroupsSpanned;
/// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
/// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
/// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
/// # use tutti_ump::tutti_units::Semitones;
/// # use tutti_ump::Address;
/// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
/// # let address = Address::from(MidiChannel::MIN);
/// # let note = NoteNumber::new(60).unwrap();
/// let bend = ChannelVoice::PerNotePitchBend { note, value: BendValue::MAX };
/// assert!(notes.receive(address, bend).is_empty()); // nothing sounds yet
/// let control = NoteControl::Pitch {
///     key: Semitones::new(60.0),
///     per_note_bend: Semitones::new(48.0),
/// };
/// assert_eq!(notes.start(address, note, Attribute::NoAttributeData, 1), [
///     NoteEvent::Started { id: 1, address, note },
///     NoteEvent::Control { id: 1, note, control },
/// ]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteEvent<Id> {
    /// A note started.
    ///
    /// The note's pitch, if it is not the key's, and the number's stored values follow as
    /// [`Control`](Self::Control)s, in [the order of a note's values](NoteControl#order).
    Started {
        /// Your name for the note.
        id: Id,
        /// Its Group and channel.
        address: Address,
        /// Its note number.
        note: NoteNumber,
    },
    /// A knob of one note took a new value.
    Control {
        /// Your name for the note.
        id: Id,
        /// The number the note was started on, which a [`NoteControl::Pitch`] is measured from.
        note: NoteNumber,
        /// The knob and its value.
        control: NoteControl,
    },
    /// A note has no value of its own for a control any more, and keeps sounding.
    ///
    /// This comes from a Per-Note Management Reset, one for each value the note had, at its
    /// start or since, in [the order of a note's values](NoteControl#order); a note that had
    /// none is sent nothing. [`reset_pressure`](PerNoteState::reset_pressure) sends it for the
    /// pressure.
    ///
    /// A listener with a value to fall back on, the channel's say, drops the note's and uses
    /// that. The `control` carries what stands in its place for one with nothing else: take it
    /// as a [`Control`](Self::Control). The pitch is the note's key's, tuned. The pressure is 0.
    /// M2-104 gives the per-note controllers no default, so these are this crate's:
    ///
    /// | Registered Per-Note Controller | value |
    /// |---|---|
    /// | Volume (7), Expression (11) | the most |
    /// | Balance (8), Pan (10), Sound Controller 5 (74) | the middle, `0x8000_0000` |
    /// | every other one, and every assignable one | 0 |
    Cleared {
        /// Your name for the note.
        id: Id,
        /// The number the note was started on.
        note: NoteNumber,
        /// The control, with the value that stands where the note's own was.
        control: NoteControl,
    },
    /// A note has had the Note Off of a [`release_channel`](PerNoteState::release_channel).
    ///
    /// It stays, and goes on following its number's controllers until [`end`](PerNoteState::end).
    Released {
        /// Your name for the note.
        id: Id,
        /// Its note number.
        note: NoteNumber,
    },
    /// A note was put out to make room for a new note, whose [`Started`](Self::Started)
    /// follows.
    ///
    /// The new note has its number: a number keeps [`LIVE_NOTES`]. Or, in a state made by
    /// [`with_notes`](PerNoteState::with_notes) with no room left, it has another number and
    /// every note of this one is put out.
    ///
    /// Nothing the state is told reaches it any more. A receiver drops no
    /// sounding note for another number's while its key is down or a pedal keeps it.
    Dropped {
        /// Your name for the note.
        id: Id,
        /// Its note number.
        note: NoteNumber,
        /// Whether it had had its Note Off. If not, no Note Off and no
        /// [`release_channel`](PerNoteState::release_channel) finds it: end its sound now.
        released: bool,
    },
}

/// One per-note value a Note Number can be told, by name.
///
/// # Examples
///
/// Where several are listed, they come in the order of the variants here, and of the controller
/// numbers within one. See the example on
/// [`Receiver::per_note`](crate::Receiver::per_note).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PerNote {
    /// Per-Note Pitch Bend.
    Bend,
    /// Poly Pressure.
    Pressure,
    /// A Registered Per-Note Controller. #3 is the pitch, its value Q7.25 semitones.
    Registered(RegisteredPerNoteController),
    /// An Assignable Per-Note Controller, by number.
    Assignable(u8),
}

const BEND_ID: u16 = 0;
const PRESSURE_ID: u16 = 1;
/// The id of the registered controller 0; the others follow by number.
const REGISTERED_ID: u16 = 2;
const ASSIGNABLE_ID: u16 = REGISTERED_ID + 256;

impl PerNote {
    /// Its place in a Note Number's list of values: the order of the variants, then of numbers.
    pub(crate) fn id(self) -> u16 {
        match self {
            Self::Bend => BEND_ID,
            Self::Pressure => PRESSURE_ID,
            Self::Registered(controller) => REGISTERED_ID + u16::from(u8::from(controller)),
            Self::Assignable(index) => ASSIGNABLE_ID + u16::from(index),
        }
    }

    pub(crate) fn from_id(id: u16) -> Option<Self> {
        match id {
            BEND_ID => Some(Self::Bend),
            PRESSURE_ID => Some(Self::Pressure),
            _ if id < ASSIGNABLE_ID => u8::try_from(id - REGISTERED_ID)
                .ok()
                .and_then(|number| RegisteredPerNoteController::try_from(number).ok())
                .map(Self::Registered),
            _ => u8::try_from(id - ASSIGNABLE_ID).ok().map(Self::Assignable),
        }
    }

    /// What a note reads of this value; the pitch and its bend are read through the sounding
    /// pitch, so they are none.
    /// Whether `value` is the one that changes nothing: a bend in the middle, or a controller
    /// at what a reset puts it back to. A note's pitch has none, since its key's is not a
    /// value told.
    pub(crate) fn is_neutral(self, value: ControlValue) -> bool {
        match self {
            Self::Bend => value == ControlValue::CENTER,
            Self::Pressure | Self::Assignable(_) => value == ControlValue::MIN,
            Self::Registered(RegisteredPerNoteController::Pitch7_25) => false,
            Self::Registered(controller) => value == neutral(controller),
        }
    }

    pub(crate) fn note_control(self, value: ControlValue) -> Option<NoteControl> {
        match self {
            Self::Bend | Self::Registered(RegisteredPerNoteController::Pitch7_25) => None,
            Self::Pressure => Some(NoteControl::Pressure(value)),
            Self::Registered(controller) => Some(NoteControl::Registered(controller, value)),
            Self::Assignable(index) => Some(NoteControl::Assignable(index, value)),
        }
    }
}

/// The value that puts a controller back (the table of [`NoteEvent::Cleared`]).
fn neutral(controller: RegisteredPerNoteController) -> ControlValue {
    use RegisteredPerNoteController as C;
    match controller {
        C::Volume | C::Expression => ControlValue::MAX,
        C::Balance | C::Pan | C::SoundController5 => ControlValue::CENTER,
        _ => ControlValue::MIN,
    }
}

impl NoteControl {
    /// The same control at the value that puts it back. A pitch is its note's key's, which this
    /// does not know.
    fn neutral(self) -> Self {
        match self {
            Self::Pitch { key, per_note_bend } => Self::Pitch { key, per_note_bend },
            Self::Pressure(_) => Self::Pressure(ControlValue::MIN),
            Self::Registered(controller, _) => Self::Registered(controller, neutral(controller)),
            Self::Assignable(index, _) => Self::Assignable(index, ControlValue::MIN),
        }
    }
}

/// What the Note Number of list `at` was told, beside its pitch, in the order of
/// [`NoteControl`], which is the order of the ids.
fn stored_controls(values: &ValuePool, at: usize) -> impl Iterator<Item = NoteControl> + '_ {
    values
        .iter(at)
        .filter_map(|(id, value)| PerNote::from_id(id)?.note_control(value))
}

/// A note of a number, with the pitch it was told (`None`: its key's).
#[derive(Debug, Clone, Copy)]
struct Entry<Id> {
    id: Id,
    own_pitch: Option<Pitch>,
    /// How far its key sounds from equal temperament: the caller's tuning.
    tuning: Semitones,
    /// Its [`per_note_bend`](crate::NotePitch::per_note_bend): everything that bends it alone
    /// (`None`: nothing does). A detached note keeps what it had.
    bend: Option<Semitones>,
    hold: Hold,
    /// A Detach: it takes no more per-note values, and has what it had of its own then.
    detached: bool,
    /// Where its [`manager::KeptValues`] are, once it has any, or
    /// [`manager::NO_PLACE`]: an entry stays small for a receiver without Manager Channels.
    kept_at: Option<manager::PlaceIndex>,
}

/// What holds a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    /// It has had no Note Off.
    Down,
    /// It has had its Note Off, or its key was lifted by a message, and it has not been let go:
    /// mostly as a pedal keeps it.
    Sustained,
    /// It has had its Note Off, or was released without one, and nothing keeps it.
    LetGo,
}

/// What is left of a note that a newer one of its number took the place of.
#[derive(Debug, Clone, Copy)]
struct Dropped<Id> {
    id: Id,
    released: bool,
    kept_at: Option<manager::PlaceIndex>,
}

/// The notes of a number, oldest first, the free places last.
#[derive(Debug, Clone, Copy)]
struct Live<Id> {
    notes: [Option<Entry<Id>>; LIVE_NOTES],
}

impl<Id: Copy + Eq + core::hash::Hash> Live<Id> {
    fn has_notes_down(&self) -> bool {
        self.notes
            .iter()
            .flatten()
            .any(|entry| entry.hold == Hold::Down)
    }

    /// Whether some note's key is down or a pedal keeps it.
    fn has_notes_sustained_or_down(&self) -> bool {
        self.notes
            .iter()
            .flatten()
            .any(|entry| entry.hold != Hold::LetGo)
    }

    fn has(&self, id: Id, hold: impl Fn(Hold) -> bool) -> bool {
        let mut notes = self.notes.iter().flatten();
        notes.any(|entry| entry.id == id && hold(entry.hold))
    }

    const NONE: Self = Live {
        notes: [None; LIVE_NOTES],
    };

    /// The notes that still respond, oldest first.
    fn responding(&self) -> impl Iterator<Item = &Entry<Id>> {
        self.notes
            .iter()
            .flatten()
            .filter(|stored| !stored.detached)
    }

    fn responding_mut(&mut self) -> impl Iterator<Item = &mut Entry<Id>> {
        self.notes
            .iter_mut()
            .flatten()
            .filter(|stored| !stored.detached)
    }

    fn note_mut(&mut self, id: Id) -> Option<&mut Entry<Id>> {
        self.notes
            .iter_mut()
            .flatten()
            .find(|stored| stored.id == id)
    }

    /// Removes the note at `at`; the later ones move up.
    fn remove_at(&mut self, at: usize) {
        self.notes[at..].rotate_left(1);
        self.notes[LIVE_NOTES - 1] = None;
    }

    /// `entry` is the newest. If the list is full the oldest goes: Note Offs and Detaches take
    /// notes oldest first, so it is the first released and the first detached. Returns the
    /// one that went.
    fn push(&mut self, entry: Entry<Id>) -> Option<Dropped<Id>> {
        let mut dropped = None;
        if self.notes.iter().all(Option::is_some) {
            dropped = self.notes[0].map(|stored| Dropped {
                id: stored.id,
                released: stored.hold != Hold::Down,
                kept_at: stored.kept_at,
            });
            self.remove_at(0);
        }
        if let Some(free) = self.notes.iter_mut().find(|stored| stored.is_none()) {
            *free = Some(entry);
        }
        dropped
    }

    /// Removes every note `id`, and returns how many there were.
    fn remove(&mut self, id: Id, places: &mut manager::KeptPlaces) -> usize {
        let mut removed = 0;
        while let Some(at) = self
            .notes
            .iter()
            .position(|stored| stored.is_some_and(|stored| stored.id == id))
        {
            if let Some(Some(gone)) = self.notes.get(at) {
                places.free(gone.kept_at);
            }
            self.remove_at(at);
            removed += 1;
        }
        removed
    }

    /// The oldest note without a Note Off takes one, which leaves its key `key`.
    fn take_note_off(&mut self, hold: Hold) -> Option<Id> {
        let entry = self
            .notes
            .iter_mut()
            .flatten()
            .find(|stored| stored.hold == Hold::Down)?;
        entry.hold = hold;
        Some(entry.id)
    }

    /// Detaches every note, which keeps `own`. Returns how many found no place to keep it.
    fn detach(&mut self, own: manager::OwnValues, places: &mut manager::KeptPlaces) -> u64 {
        let mut without = 0;
        for entry in self.notes.iter_mut().flatten() {
            if !entry.detached {
                match places.find_or_take(&mut entry.kept_at) {
                    Some(kept) => kept.own = own,
                    None => without += 1,
                }
            }
            entry.detached = true;
        }
        without
    }

    /// Every responding note is told `pitch`.
    fn set_pitch_of_all(&mut self, pitch: Pitch) {
        for entry in self.responding_mut() {
            entry.own_pitch = Some(pitch);
        }
    }

    /// Every responding note forgets the pitch and the bend it was told.
    fn reset(&mut self) {
        for entry in self.responding_mut() {
            entry.own_pitch = None;
            entry.bend = None;
        }
    }
}

/// The pitch of a note of `key` before any bend, as a note number: its `own_pitch`,
/// else its key moved by `tuning`. A told pitch stands for both: M2-104 sections 7.4.15.2
/// (Pitch 7.25) and 7.4.15.3 (Attribute Pitch 7.9) have it override what the MIDI Tuning
/// Standard set.
fn key_pitch(key: NoteNumber, own_pitch: Option<Pitch>, tuning: Semitones) -> Semitones {
    match own_pitch {
        Some(pitch) => pitch.to_semitones(),
        None => Semitones::new(f64::from(key.get()) + tuning.get()),
    }
}

/// How far the Per-Note Pitch Bend `bend` moves its note; a note never bent, not at all.
fn per_note_bend(bend: Option<Semitones>) -> Semitones {
    bend.unwrap_or(Semitones::new(0.0))
}

/// The knob `of` as a note that `has` this from its channels takes it, where they give it.
fn control_from_channels(has: manager::Combined, of: NoteControl) -> Option<NoteControl> {
    match of {
        NoteControl::Pressure(_) => Some(NoteControl::Pressure(has.pressure)),
        NoteControl::Registered(knob @ RegisteredPerNoteController::SoundController5, _) => {
            Some(NoteControl::Registered(knob, has.timbre))
        }
        _ => None,
    }
}

/// The Per-Note Pitch Bend `bend` with what the note's channels add.
fn with_channels(bend: Option<Semitones>, channels: Semitones) -> Option<Semitones> {
    if channels == Semitones::new(0.0) {
        bend
    } else {
        Some(per_note_bend(bend) + channels)
    }
}

/// The pitch a note of `key` sounds at: its [`key_pitch`], offset by its [`per_note_bend`]
/// (M2-104 section 7.4.15), in Q7.25.
fn sounding(
    key: NoteNumber,
    own_pitch: Option<Pitch>,
    tuning: Semitones,
    bend: Option<Semitones>,
) -> Pitch {
    let sum = key_pitch(key, own_pitch, tuning).get() + per_note_bend(bend).get();
    Pitch::from_q7_25(0).offset_by(Semitones::new(sum))
}

/// The [`NoteControl::Pitch`] of a note.
fn pitch_control(
    key: NoteNumber,
    own_pitch: Option<Pitch>,
    tuning: Semitones,
    bend: Option<Semitones>,
) -> NoteControl {
    NoteControl::Pitch {
        key: key_pitch(key, own_pitch, tuning),
        per_note_bend: per_note_bend(bend),
    }
}

/// The per-note knobs, pressure and bend of every note, and which notes are sounding.
///
/// Give each note a name of your own when it starts. Then hand in the messages, and read back
/// events for the notes they reach.
///
/// # Examples
///
/// Press a key, press harder, and release:
///
/// ```
/// # use tutti_ump::function_block::GroupsSpanned;
/// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
/// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
/// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
/// # use tutti_ump::tutti_units::Semitones;
/// # use tutti_ump::Address;
/// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
/// # let address = Address::from(MidiChannel::MIN);
/// # let note = NoteNumber::new(60).unwrap();
/// // A key is pressed.
/// assert_eq!(notes.start(address, note, Attribute::NoAttributeData, 7),
///            [NoteEvent::Started { id: 7, address, note }]);
/// // The player leans on it.
/// let press = ChannelVoice::PolyPressure { note, value: ControlValue::MAX };
/// assert_eq!(notes.receive(address, press).len(), 1);
/// // Released: the note still sounds its tail until you end it.
/// assert_eq!(notes.receive_note_off(address, note), Some(7));
/// notes.end(address, note, 7);
/// ```
///
/// # Which notes a message reaches
///
/// State is kept for each Group, channel and note number (section 2.1.2 keeps a Group's channels
/// apart). A per-note controller, key pressure or per-note bend is stored even while no note
/// sounds, and the next Note On starts with it (section 7.4.15.2, Appendix C.3).
///
/// A value the state has no room for ([`PerNoteCapacity`]) is refused: it is counted, it is not
/// stored, and no note is told it. A value already stored always takes a new one.
///
/// A message reaches every note of its number that has not been detached or ended. A Note Off
/// does not end a note, so its tail still reacts (section 7.4.5: after a Detach, all playing and
/// previous notes stop reacting, so before it they react).
///
/// # Note Off
///
/// A Note Off names no id. It goes to the oldest note of its number that has had none, detached
/// or not. M2-104 does not say which of two notes a Note Off ends, and this order ends them as
/// they were struck.
///
/// # Per-Note Management
///
/// *Detach* makes the number's notes stop taking per-note values. They keep what they have, no
/// event is sent, and the next Note On has a new id. *Reset* clears the stored values for future
/// notes and resets the notes not detached. With both, Detach runs first (section 7.4.5).
///
/// # How a note's pitch is worked out
///
/// Section 7.4.15 lists what sets a pitch. The note number is the default. Registered Per-Note
/// Controller #3 (Pitch 7.25) and the Note On's Attribute Pitch 7.9 replace it. The attribute
/// counts for its one note only and is not stored (section 7.4.15.3).
///
/// Per-Note Pitch Bend then moves it up or down. Its sensitivity is the channel's RPN 00/07
/// setting, measured from the note's current pitch (section 7.4.13). The result stops at the ends
/// of the Q7.25 range.
///
/// The channel's own Pitch Bend and Channel Tuning are not included, so the instrument applies
/// them. A pitch is sent when a note starts, if it is not the key's, and whenever the bend, the
/// pitch or the range changes, in any order. So an instrument with one tuning per note takes it
/// as it is.
///
/// # Reset All Controllers
///
/// Reset All Controllers does not touch per-note state (Appendix B.2), except for key pressure,
/// which RP-015 resets. Call [`reset_pressure`](Self::reset_pressure) for that.
/// [`receive`](Self::receive) reads no Control Change, Note On or Note Off.
///
/// # Memory
///
/// [`new`](Self::new) allocates a few hundred KiB for each Group (128 notes on 16 channels) and
/// eight bytes for each value it has room for. Most of that is for the notes themselves, up to
/// [`LIVE_NOTES`] on every Note Number. [`with_notes`](Self::with_notes) makes room for the number
/// of notes you name, and takes two bytes for each Note Number without one. Nothing allocates
/// after either.
///
/// A note is found by its id in a table with room for every note there can be, so finding one
/// costs the same however many there are. That is what `Id` is [`Hash`](core::hash::Hash) for.
///
/// It makes no sound and owns no voice (one sounding copy of a note). So an instrument and a
/// plugin host share one copy of the rules.
#[derive(Debug)]
pub struct PerNoteState<Id> {
    groups: usize,
    default_range: Semitones,
    /// What each (Group, channel, Note Number) was told: one list each, numbered
    /// `(group * 16 + channel) * 128 + note`.
    values: ValuePool,
    /// The notes of each that respond, numbered as the lists of `values`.
    live: live::LiveNotes<Id>,
    /// The number each live note is one of, by its id: the notes of `live`, one node each.
    ids: Ids<Id>,
    /// Each channel's Per-Note Pitch Bend sensitivity, `group * 16 + channel`.
    ranges: Vec<Semitones>,
    /// For each channel, the Pitch Control of a note at full Poly Pressure (CA-022).
    pressure_ranges: Vec<Semitones>,
    /// The channels with a Manager Channel, and what they read.
    managers: manager::Managers,
    /// The keys of each channel of the first Group that have a note, so that a message that
    /// moves a channel reads those alone.
    sounding: [u128; CHANNELS],
    /// The values released and detached notes keep.
    places: manager::KeptPlaces,
    /// What found no room.
    losses: Losses,
    out: Vec<NoteEvent<Id>>,
}

impl<Id: Copy + Eq + core::hash::Hash> Clone for PerNoteState<Id> {
    /// A copy with its event buffer as roomy as the original's: a derived
    /// clone would shrink it, and receiving must never grow it.
    fn clone(&self) -> Self {
        Self {
            groups: self.groups,
            default_range: self.default_range,
            values: self.values.clone(),
            live: self.live.clone(),
            ids: self.ids.clone(),
            ranges: self.ranges.clone(),
            pressure_ranges: self.pressure_ranges.clone(),
            managers: self.managers,
            sounding: self.sounding,
            places: self.places.clone(),
            losses: self.losses,
            out: Vec::with_capacity(self.out.capacity()),
        }
    }
}

impl<Id: Copy + Eq + core::hash::Hash> PerNoteState<Id> {
    /// Creates the state for `groups` Groups, with room for `capacity` values between them.
    ///
    /// Every channel's Per-Note Pitch Bend Sensitivity starts at `default_range` (section 7.4.13
    /// gives no default). Nothing allocates after this call.
    ///
    /// Every Note Number has room for [`LIVE_NOTES`] notes, so the notes of one number never
    /// drop those of another. [`with_notes`](Self::with_notes) takes less memory.
    ///
    /// A message or note for a Group past `groups` is ignored: the calls return no events, and
    /// [`receive_note_off`](Self::receive_note_off) returns `None`.
    ///
    /// # Examples
    ///
    /// A plugin with one Group and a Per-Note Pitch Bend Sensitivity of 48 semitones:
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::function_block::GroupsSpanned;
    /// use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// use tutti_midi_receiver::midi1::MidiChannel;
    /// use tutti_ump::midi2::Attribute;
    /// use tutti_midi_receiver::{PerNoteCapacity, PerNoteState};
    /// use tutti_ump::Address;
    /// use tutti_ump::tutti_units::Semitones;
    ///
    /// let one = GroupsSpanned::new(1).unwrap();
    /// let mut notes = PerNoteState::<u32>::new(one, Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// let note = NoteNumber::new(60).unwrap();
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// assert!(!notes.start(address, note, Attribute::NoAttributeData, 1).is_empty());
    /// // The second Group is past what was asked for.
    /// let second = Address { group: Group::new(1).unwrap(), ..address };
    /// assert!(notes.start(second, note, Attribute::NoAttributeData, 2).is_empty());
    /// ```
    #[must_use]
    pub fn new(groups: GroupsSpanned, default_range: Semitones, capacity: PerNoteCapacity) -> Self {
        let numbers = usize::from(groups.get()) * CHANNELS * KEYS;
        Self::sized(groups, default_range, capacity, numbers)
    }

    /// Creates the state as [`new`](Self::new) does, with room for `notes` notes at once.
    ///
    /// The notes may be on any Note Numbers, so as many numbers as `notes` can have notes at a
    /// time. A number still keeps at most [`LIVE_NOTES`]. A number gives up its room when its
    /// last note has [ended](Self::end). Count the notes that are still fading too: a note keeps
    /// its room from its start to its end.
    ///
    /// When there is no room for a note of another number, [`start`](Self::start) drops every
    /// note of one number and reports each as [`NoteEvent::Dropped`], before the new note's
    /// [`NoteEvent::Started`]. It takes a number whose notes have all had their Note Off, the one
    /// whose last start or Note Off is longest ago. Only where every number has a note that has
    /// had none does it take one of those, again the longest ago, and each such note is counted
    /// in [`Losses::evicted`].
    ///
    /// Values are not notes: a number with no note takes and keeps them as before.
    ///
    /// Finding the number to drop reads each of the `notes` places once, and only a start that
    /// needs one does it.
    ///
    /// # Examples
    ///
    /// Room for two notes, and a third key:
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// use tutti_midi_receiver::{NoteEvent, PerNoteCapacity, PerNoteState};
    /// use tutti_ump::Address;
    /// use tutti_ump::function_block::GroupsSpanned;
    /// use tutti_ump::midi2::Attribute;
    /// use tutti_ump::tutti_units::Semitones;
    ///
    /// let mut notes = PerNoteState::<u32>::with_notes(
    ///     GroupsSpanned::MIN,
    ///     Semitones::new(48.0),
    ///     PerNoteCapacity::DEFAULT,
    ///     NonZeroUsize::new(2).unwrap(),
    /// );
    /// let address = Address::from(MidiChannel::MIN);
    /// let key = |number| NoteNumber::new(number).unwrap();
    /// notes.start(address, key(60), Attribute::NoAttributeData, 1);
    /// notes.start(address, key(62), Attribute::NoAttributeData, 2);
    /// notes.receive_note_off(address, key(62));
    ///
    /// let events = notes.start(address, key(64), Attribute::NoAttributeData, 3);
    /// let dropped = NoteEvent::Dropped { id: 2, note: key(62), released: true };
    /// assert_eq!(events[0], dropped);
    /// ```
    #[must_use]
    pub fn with_notes(
        groups: GroupsSpanned,
        default_range: Semitones,
        capacity: PerNoteCapacity,
        notes: NonZeroUsize,
    ) -> Self {
        Self::sized(groups, default_range, capacity, notes.get())
    }

    fn sized(
        groups: GroupsSpanned,
        default_range: Semitones,
        capacity: PerNoteCapacity,
        notes: usize,
    ) -> Self {
        let groups = usize::from(groups.get());
        let live = live::LiveNotes::new(groups * CHANNELS * KEYS, notes);
        let ids = Ids::new(live.note_capacity());
        let events = event_capacity(notes, usize::from(capacity.get()));
        Self {
            groups,
            default_range,
            values: ValuePool::new(groups * CHANNELS * KEYS, capacity.get()),
            live,
            ids,
            ranges: vec![default_range; groups * CHANNELS],
            pressure_ranges: vec![Semitones::new(0.0); groups * CHANNELS],
            managers: manager::Managers::NONE,
            sounding: [0; CHANNELS],
            places: manager::KeptPlaces::NONE,
            losses: Losses::ZERO,
            out: Vec::with_capacity(events),
        }
    }

    /// Returns how much was lost to the bounds [`PerNoteCapacity`] and [`LIVE_NOTES`].
    ///
    /// A value with no room is [refused](Losses::refused). A note put out before its Note Off,
    /// which can then never find it, is [evicted](Losses::evicted); one put out after it is not
    /// counted.
    ///
    /// The count only grows, and [`clear`](Self::clear) keeps it.
    ///
    /// # Examples
    ///
    /// A fifth note on one key puts out the first:
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::Attribute;
    /// # use tutti_midi_receiver::{NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// use tutti_ump::tutti_units::Losses;
    ///
    /// for id in 0..4 {
    ///     notes.start(address, note, Attribute::NoAttributeData, id);
    /// }
    /// assert_eq!(notes.start(address, note, Attribute::NoAttributeData, 4), [
    ///     NoteEvent::Dropped { id: 0, note, released: false },
    ///     NoteEvent::Started { id: 4, address, note },
    /// ]);
    /// assert_eq!(notes.losses(), Losses::evicted(1));
    /// ```
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.losses
    }

    /// The state of one Group that keeps every value and tracks no note: a record of what was
    /// sent.
    pub(crate) fn without_notes(default_range: Semitones, capacity: PerNoteCapacity) -> Self {
        Self {
            groups: 1,
            default_range,
            values: ValuePool::new(CHANNELS * KEYS, capacity.get()),
            live: live::LiveNotes::new(0, 0),
            ids: Ids::new(0),
            ranges: vec![default_range; CHANNELS],
            pressure_ranges: vec![Semitones::new(0.0); CHANNELS],
            managers: manager::Managers::NONE,
            sounding: [0; CHANNELS],
            places: manager::KeptPlaces::NONE,
            losses: Losses::ZERO,
            out: Vec::with_capacity(MAX_EVENTS),
        }
    }

    /// Drops everything stored: values, notes and sensitivities (back to the default).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// let bend = ChannelVoice::PerNotePitchBend { note, value: BendValue::MAX };
    /// notes.receive(address, bend);
    /// notes.clear();
    /// // The bend is gone, so only the start is reported.
    /// assert_eq!(notes.start(address, note, Attribute::NoAttributeData, 1).len(), 1);
    /// ```
    pub fn clear(&mut self) {
        self.values.clear_all();
        self.end_all();
        self.ranges.fill(self.default_range);
        self.pressure_ranges.fill(Semitones::new(0.0));
    }

    fn channel_index(&self, address: Address) -> Option<usize> {
        let group = address.group.index();
        (group < self.groups).then(|| group * CHANNELS + address.channel.index())
    }

    fn slot(&self, address: Address, note: NoteNumber) -> Option<usize> {
        Some(self.channel_index(address)? * KEYS + usize::from(note.get()))
    }

    /// Reads one message on `address` and returns what it means for the notes.
    ///
    /// It takes the per-note controllers, key pressure, per-note bend, Per-Note Management and RPN
    /// 00/07 (also its relative form). Every other message returns nothing. A Note On is yours to
    /// [`start`](Self::start), and a Note Off yours to match with
    /// [`receive_note_off`](Self::receive_note_off).
    ///
    /// The returned events are valid until the next call. A registered per-note controller number
    /// that Appendix A reserves is ignored.
    ///
    /// # Examples
    ///
    /// A Per-Note Management Reset of a note that was pressed:
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// use tutti_ump::midi2::PerNoteManagement;
    ///
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// notes.receive(address, ChannelVoice::PolyPressure { note, value: ControlValue::MAX });
    /// let reset = PerNoteManagement::Reset.voice(note);
    /// let control = NoteControl::Pressure(ControlValue::MIN);
    /// assert_eq!(notes.receive(address, reset), [NoteEvent::Cleared { id: 1, note, control }]);
    /// ```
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
            } => self.set_note_value(address, note, PerNote::Registered(controller), value),
            ChannelVoice::AssignablePerNoteController {
                note,
                controller,
                value,
            } => self.set_note_value(address, note, PerNote::Assignable(controller), value),
            ChannelVoice::PerNotePitchBend { note, value } => {
                let value = ControlValue::new(u32::from(value));
                self.set_note_value(address, note, PerNote::Bend, value);
            }
            ChannelVoice::PolyPressure { note, value } => {
                self.set_note_value(address, note, PerNote::Pressure, value);
            }
            ChannelVoice::PerNoteManagement { note, management } => {
                self.receive_management(address, note, management);
            }
            ChannelVoice::RegisteredController { controller, value }
                if controller == Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND =>
            {
                // Q7.25 semitones (M2-104 section 7.4.13), as a Pitch is.
                let range = Pitch::from_q7_25(value.get()).to_semitones();
                self.change_sensitivity(address, |_| range);
            }
            ChannelVoice::RelativeRegisteredController { controller, data }
                if controller == Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND =>
            {
                // A delta in the word's units (section 7.4.8), which stops at
                // either end of the word.
                self.change_sensitivity(address, |now| {
                    let word = sensitivity_data(now).saturating_add_signed(data);
                    Pitch::from_q7_25(word.get()).to_semitones()
                });
            }
            _ => {}
        }
        &self.out
    }

    /// Starts a note under your `id`, and returns what it begins with.
    ///
    /// Call it for a Note On. An instrument that moves a sounding voice to a new key (*legato*)
    /// calls it for the new key too. The answer is [`NoteEvent::Dropped`] if a note had to make
    /// room, then [`NoteEvent::Started`], then the pitch if the `attribute`, a stored pitch or a
    /// bend gives one, and the number's stored values.
    ///
    /// The key is tuned in equal temperament. [`start_tuned`](Self::start_tuned) says otherwise.
    ///
    /// # Examples
    ///
    /// See the example on [`PerNoteState`].
    pub fn start(
        &mut self,
        address: Address,
        note: NoteNumber,
        attribute: Attribute,
        id: Id,
    ) -> &[NoteEvent<Id>] {
        self.start_tuned(address, note, attribute, Semitones::new(0.0), id)
    }

    /// [`start`](Self::start) for a key that sounds `tuning` semitones away from equal temperament.
    ///
    /// Use it with a tuning program or a Scale/Octave Tuning. A per-note bend is an offset from the
    /// tuned pitch (M2-104 section 7.4.15). So a bent note's [`NoteControl::Pitch`] includes the
    /// tuning. A pitch you were sent replaces it.
    ///
    /// # Examples
    ///
    /// A key tuned a quarter tone flat, then bent all the way up:
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// let flat = Semitones::new(-0.5);
    /// assert_eq!(notes.start_tuned(address, note, Attribute::NoAttributeData, flat, 1).len(), 1);
    /// let up = ChannelVoice::PerNotePitchBend { note, value: BendValue::MAX };
    /// let control = NoteControl::Pitch {
    ///     key: Semitones::new(59.5),
    ///     per_note_bend: Semitones::new(48.0),
    /// };
    /// assert_eq!(notes.receive(address, up), [NoteEvent::Control { id: 1, note, control }]);
    /// ```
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
        let stored = self.values.get(
            at,
            PerNote::Registered(RegisteredPerNoteController::Pitch7_25).id(),
        );
        // The attribute overrides what the number has, for this note alone.
        let own_pitch = attribute
            .pitch()
            .or(stored.map(|value| Pitch::from_q7_25(value.get())));
        let bend = self.slot_bend(at, address);
        if let Some(keys) = self.sounding.get_mut(at / KEYS) {
            *keys |= 1 << (at % KEYS);
        }
        if let Some(other) = self.live.number_to_drop(at) {
            self.drop_number(other);
        }
        let dropped = self.live.push(
            at,
            Entry {
                id,
                own_pitch,
                tuning,
                bend,
                hold: Hold::Down,
                detached: false,
                kept_at: None,
            },
        );
        if let Some(Dropped {
            id,
            released,
            kept_at,
        }) = dropped
        {
            self.ids.remove(id, at);
            self.places.free(kept_at);
            self.losses += Losses::evicted(u64::from(!released));
            self.out.push(NoteEvent::Dropped { id, note, released });
        }
        // A record of what was sent tracks no note.
        if self.live.note_capacity() != 0 {
            self.ids.insert(id, at);
        }
        self.out.push(NoteEvent::Started { id, address, note });
        // A note told nothing sounds at its tuned key, which is the
        // instrument's own default: no event.
        let combined = self.managers.pitch(at / KEYS, None);
        if sounding(note, own_pitch, tuning, bend) != sounding(note, None, tuning, None)
            || combined != Semitones::new(0.0)
        {
            let bend = with_channels(bend, combined);
            let control = pitch_control(note, own_pitch, tuning, bend);
            self.out.push(NoteEvent::Control { id, note, control });
        }
        for control in stored_controls(&self.values, at) {
            self.out.push(NoteEvent::Control { id, note, control });
        }
        &self.out
    }

    /// Drops every note of number `at`, and reports each.
    fn drop_number(&mut self, at: usize) {
        let Some(live) = self.live.get_mut(at) else {
            return;
        };
        let gone = core::mem::replace(live, Live::NONE);
        self.live.notes_removed(at);
        let note = Self::key(at);
        for entry in gone.notes.iter().flatten() {
            self.ids.remove(entry.id, at);
            self.places.free(entry.kept_at);
            let (id, released) = (entry.id, entry.hold != Hold::Down);
            self.losses += Losses::evicted(u64::from(!released));
            self.out.push(NoteEvent::Dropped { id, note, released });
        }
        if let Some(keys) = self.sounding.get_mut(at / KEYS) {
            *keys &= !(1 << (at % KEYS));
        }
    }

    /// Changes the tuning of note `id`, and returns its new pitch if you need to be told.
    ///
    /// Only a bent note with no pitch of its own needs a new [`NoteControl::Pitch`]. For any other,
    /// your own tuning or the sent pitch already stands.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// // Not bent: nothing to report.
    /// assert!(notes.retune(address, note, 1, Semitones::new(0.5)).is_empty());
    /// notes.receive(address, ChannelVoice::PerNotePitchBend { note, value: BendValue::CENTER });
    /// let control = NoteControl::Pitch {
    ///     key: Semitones::new(59.5),
    ///     per_note_bend: Semitones::new(0.0),
    /// };
    /// assert_eq!(notes.retune(address, note, 1, Semitones::new(-0.5)),
    ///            [NoteEvent::Control { id: 1, note, control }]);
    /// ```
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
        let managers = &self.managers;
        let places = &self.places;
        if let Some(entry) = self.live.get_mut(at).and_then(|live| live.note_mut(id))
            && entry.tuning != tuning
        {
            entry.tuning = tuning;
            let combined = managers.pitch(at / KEYS, manager::kept(places, entry));
            if entry.own_pitch.is_none()
                && (entry.bend.is_some() || combined != Semitones::new(0.0))
            {
                let control =
                    pitch_control(note, None, tuning, with_channels(entry.bend, combined));
                self.out.push(NoteEvent::Control { id, note, control });
            }
        }
        &self.out
    }

    /// Returns the id a Note Off is for: the oldest note of the number that has had none.
    ///
    /// Returns `None` if there is none. The note stays and keeps reacting until
    /// [`end`](Self::end).
    ///
    /// # Examples
    ///
    /// Two notes on one key are released in the order they were struck:
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// notes.start(address, note, Attribute::NoAttributeData, 2);
    /// assert_eq!(notes.receive_note_off(address, note), Some(1));
    /// assert_eq!(notes.receive_note_off(address, note), Some(2));
    /// assert_eq!(notes.receive_note_off(address, note), None);
    /// ```
    pub fn receive_note_off(&mut self, address: Address, note: NoteNumber) -> Option<Id> {
        let at = self.slot(address, note)?;
        self.live.take_note_off(at, Hold::LetGo)
    }

    /// As [`receive_note_off`](Self::receive_note_off) for a Note Off that ends no sound: the
    /// note is not let go.
    pub(crate) fn receive_ignored_note_off(&mut self, address: Address, note: NoteNumber) {
        if let Some(at) = self.slot(address, note) {
            self.live.take_note_off(at, Hold::Sustained);
        }
    }

    /// The number's stored Per-Note Pitch Bend over the channel's sensitivity.
    /// What bends a note of the number at `at` alone: its Per-Note Pitch Bend, and the Pitch
    /// Control its Poly Pressure gives it (CA-022). `None` when neither does.
    fn slot_bend(&self, at: usize, address: Address) -> Option<Semitones> {
        let channel = self.channel_index(address);
        let range = channel.map_or(self.default_range, |channel| self.ranges[channel]);
        let bend = self
            .values
            .get(at, BEND_ID)
            .map(|value| range * Bipolar::round_from(BendValue::new(value.get())).get());
        let at_full = channel.map_or(Semitones::new(0.0), |channel| self.pressure_ranges[channel]);
        // Without a range, the pressure is not looked up.
        let pressed = (at_full != Semitones::new(0.0))
            .then(|| self.values.get(at, PRESSURE_ID))
            .flatten()
            .map(|value| at_full * Normalized::round_from(value).get())
            .filter(|&share| share != Semitones::new(0.0));
        match (bend, pressed) {
            (Some(bend), Some(pressed)) => Some(bend + pressed),
            (bend, pressed) => bend.or(pressed),
        }
    }

    /// Gives the notes of the number at `at` that respond what bends each alone now, and says
    /// so for each whose pitch that moves.
    fn follow_pitch(&mut self, at: usize, address: Address) {
        let note = Self::key(at);
        let bend = self.slot_bend(at, address);
        let managers = &self.managers;
        let places = &self.places;
        for entry in self
            .live
            .get_mut(at)
            .into_iter()
            .flat_map(Live::responding_mut)
        {
            if per_note_bend(entry.bend) == per_note_bend(bend) {
                entry.bend = bend;
                continue;
            }
            entry.bend = bend;
            let (id, tuning) = (entry.id, entry.tuning);
            let told = with_channels(
                bend,
                managers.pitch(at / KEYS, manager::kept(places, entry)),
            );
            let control = pitch_control(note, entry.own_pitch, tuning, told);
            // No pitch of its own is left: it is its key's again.
            self.out
                .push(if entry.own_pitch.is_none() && told.is_none() {
                    NoteEvent::Cleared { id, note, control }
                } else {
                    NoteEvent::Control { id, note, control }
                });
        }
    }

    /// Sets the Pitch Control of a note of `address`'s channel at full Poly Pressure, the
    /// destination CA-022 gives Polyphonic Key Pressure: 0 at first. A note has its share of it,
    /// by its pressure, in its [`per_note_bend`](crate::NotePitch::per_note_bend).
    ///
    /// Returns the [`NoteEvent::Control`] of each sounding note this moves.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, ChannelVoice, ControlValue};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// notes.receive(address, ChannelVoice::PolyPressure { note, value: ControlValue::MAX });
    /// let control = NoteControl::Pitch {
    ///     key: Semitones::new(60.0),
    ///     per_note_bend: Semitones::new(2.0),
    /// };
    /// assert_eq!(
    ///     notes.set_poly_key_pressure_pitch_control(address, Semitones::new(2.0)),
    ///     [NoteEvent::Control { id: 1, note, control }],
    /// );
    /// ```
    pub fn set_poly_key_pressure_pitch_control(
        &mut self,
        address: Address,
        at_full: Semitones,
    ) -> &[NoteEvent<Id>] {
        self.out.clear();
        let Some(channel) = self.channel_index(address) else {
            return &self.out;
        };
        if self.pressure_ranges[channel] == at_full {
            return &self.out;
        }
        self.pressure_ranges[channel] = at_full;
        for at in channel * KEYS..(channel + 1) * KEYS {
            if self.values.get(at, PRESSURE_ID).is_some() {
                self.follow_pitch(at, address);
            }
        }
        &self.out
    }

    /// Returns what
    /// [`set_poly_key_pressure_pitch_control`](Self::set_poly_key_pressure_pitch_control) last
    /// gave `address`'s channel.
    #[must_use]
    pub fn poly_key_pressure_pitch_control(&self, address: Address) -> Semitones {
        self.channel_index(address)
            .map_or(Semitones::new(0.0), |channel| self.pressure_ranges[channel])
    }

    /// The Note Number of slot `at`.
    fn key(at: usize) -> NoteNumber {
        u8::try_from(at % KEYS)
            .ok()
            .and_then(NoteNumber::new)
            .unwrap_or(NoteNumber::MAX)
    }

    /// A value arrives: it becomes the number's stored one and moves every live note of the
    /// number. With no room for it, it does neither.
    fn set_note_value(
        &mut self,
        address: Address,
        note: NoteNumber,
        which: PerNote,
        value: ControlValue,
    ) {
        let Some(at) = self.slot(address, note) else {
            return;
        };
        if !self.values.insert(at, which.id(), value) {
            self.losses += Losses::refused(1);
            return;
        }
        if which == PerNote::Pressure
            && self.poly_key_pressure_pitch_control(address) != Semitones::new(0.0)
        {
            self.follow_pitch(at, address);
        }
        match which.note_control(value) {
            Some(control) => {
                for entry in self.live.get(at).into_iter().flat_map(Live::responding) {
                    let id = entry.id;
                    let control = self
                        .combined(at, entry)
                        .and_then(|has| control_from_channels(has, control))
                        .unwrap_or(control);
                    self.out.push(NoteEvent::Control { id, note, control });
                }
            }
            None => {
                if which != PerNote::Bend
                    && let Some(live) = self.live.get_mut(at)
                {
                    live.set_pitch_of_all(Pitch::from_q7_25(value.get()));
                }
                self.send_pitches(at, address);
            }
        }
    }

    /// Each live note of slot `at` is told its sounding pitch.
    fn send_pitches(&mut self, at: usize, address: Address) {
        let note = Self::key(at);
        let bend = self.slot_bend(at, address);
        let managers = &self.managers;
        let places = &self.places;
        for entry in self
            .live
            .get_mut(at)
            .into_iter()
            .flat_map(Live::responding_mut)
        {
            entry.bend = bend;
            let bend = with_channels(
                bend,
                managers.pitch(at / KEYS, manager::kept(places, entry)),
            );
            let control = pitch_control(note, entry.own_pitch, entry.tuning, bend);
            let id = entry.id;
            self.out.push(NoteEvent::Control { id, note, control });
        }
    }

    fn receive_management(
        &mut self,
        address: Address,
        note: NoteNumber,
        management: PerNoteManagement,
    ) {
        let Some(at) = self.slot(address, note) else {
            return;
        };
        let own = self.stored_own(at);
        if management.detaches()
            && let Some(live) = self.live.get_mut(at)
        {
            let without = live.detach(own, &mut self.places);
            // A note without a Manager Channel reads its own values nowhere else.
            if self.managers.any() {
                self.losses += Losses::refused(without);
            }
        }
        if management.resets() {
            let note = Self::key(at);
            let managers = &self.managers;
            let places = &self.places;
            for entry in self
                .live
                .get_mut(at)
                .into_iter()
                .flat_map(Live::responding_mut)
            {
                let id = entry.id;
                let combined = managers.combined(at / KEYS, manager::kept(places, entry));
                let pitch = managers.pitch(at / KEYS, manager::kept(places, entry));
                if entry.own_pitch.is_some() || entry.bend.is_some() {
                    let control =
                        pitch_control(note, None, entry.tuning, with_channels(None, pitch));
                    self.out.push(NoteEvent::Cleared { id, note, control });
                }
                for control in stored_controls(&self.values, at) {
                    // What its channels give it stays.
                    if let Some(control) =
                        combined.and_then(|left| control_from_channels(left, control))
                    {
                        self.out.push(NoteEvent::Control { id, note, control });
                        continue;
                    }
                    let control = control.neutral();
                    self.out.push(NoteEvent::Cleared { id, note, control });
                }
            }
            self.values.clear(at);
            if let Some(live) = self.live.get_mut(at) {
                live.reset();
            }
        }
    }

    /// The channel's sensitivity becomes `change` of what it is.
    fn change_sensitivity(
        &mut self,
        address: Address,
        change: impl FnOnce(Semitones) -> Semitones,
    ) {
        let Some(channel) = self.channel_index(address) else {
            return;
        };
        self.ranges[channel] = change(self.ranges[channel]);
        for at in channel * KEYS..(channel + 1) * KEYS {
            if self.values.get(at, BEND_ID).is_some() {
                self.send_pitches(at, address);
            }
        }
    }

    /// Removes the key pressure of every Note Number of `address`'s channel, as Reset All
    /// Controllers does (RP-015).
    ///
    /// Each note that had one is sent [`NoteEvent::Cleared`]. The other per-note controllers
    /// stay (M2-104 Appendix B.2). The events are valid until the next call.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, ChannelVoice, ControlValue};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// notes.receive(address, ChannelVoice::PolyPressure { note, value: ControlValue::MAX });
    /// let control = NoteControl::Pressure(ControlValue::MIN);
    /// assert_eq!(notes.reset_pressure(address), [NoteEvent::Cleared { id: 1, note, control }]);
    /// assert!(notes.reset_pressure(address).is_empty());
    /// ```
    pub fn reset_pressure(&mut self, address: Address) -> &[NoteEvent<Id>] {
        self.out.clear();
        let Some(channel) = self.channel_index(address) else {
            return &self.out;
        };
        for (key, note) in (0..).map_while(NoteNumber::new).enumerate() {
            let at = channel * KEYS + key;
            if self.values.remove(at, PRESSURE_ID) {
                for entry in self.live.get(at).into_iter().flat_map(Live::responding) {
                    let id = entry.id;
                    let left = self
                        .combined(at, entry)
                        .map_or(ControlValue::MIN, |has| has.pressure);
                    let control = NoteControl::Pressure(left);
                    self.out.push(if left == ControlValue::MIN {
                        NoteEvent::Cleared { id, note, control }
                    } else {
                        NoteEvent::Control { id, note, control }
                    });
                }
                if self.pressure_ranges[channel] != Semitones::new(0.0) {
                    self.follow_pitch(at, address);
                }
            }
        }
        &self.out
    }

    /// Releases every note of `address`'s channel that has had no Note Off, as All Sound Off and
    /// All Notes Off do.
    ///
    /// Each is reported as [`NoteEvent::Released`], by note number, the oldest first. It stays,
    /// and follows its number's controllers as after a Note Off, until [`end`](Self::end).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::Attribute;
    /// # use tutti_midi_receiver::{NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// assert!(notes.has_notes_down());
    /// assert_eq!(notes.release_channel(address), [NoteEvent::Released { id: 1, note }]);
    /// assert!(!notes.has_notes_down());
    /// assert_eq!(notes.receive_note_off(address, note), None);
    /// ```
    pub fn release_channel(&mut self, address: Address) -> &[NoteEvent<Id>] {
        self.out.clear();
        let Some(channel) = self.channel_index(address) else {
            return &self.out;
        };
        for at in channel * KEYS..(channel + 1) * KEYS {
            let note = Self::key(at);
            let out = &mut self.out;
            self.live.set_hold(
                at,
                |entry| entry.hold == Hold::Down,
                Hold::LetGo,
                |id| out.push(NoteEvent::Released { id, note }),
            );
        }
        &self.out
    }

    /// Returns whether some note, on any channel, has had no Note Off.
    ///
    /// See the example on [`release_channel`](Self::release_channel).
    #[must_use]
    pub fn has_notes_down(&self) -> bool {
        self.live.iter().any(Live::has_notes_down)
    }

    /// Says note `id` has fully ended, so that nothing reaches it any more.
    ///
    /// Call it when its voice is freed, or when a plugin says its note ended. A Note Off alone does
    /// not end a note, since its tail still reacts.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0), PerNoteCapacity::DEFAULT);
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// notes.start(address, note, Attribute::NoAttributeData, 2);
    /// notes.end(address, note, 1);
    /// let press = ChannelVoice::PolyPressure { note, value: ControlValue::MAX };
    /// assert_eq!(notes.receive(address, press).len(), 1);
    /// ```
    pub fn end(&mut self, address: Address, note: NoteNumber, id: Id) {
        if let Some(at) = self.slot(address, note)
            && let Some(live) = self.live.get_mut(at)
        {
            for _ in 0..live.remove(id, &mut self.places) {
                self.ids.remove(id, at);
            }
            if live.notes[0].is_none()
                && let Some(keys) = self.sounding.get_mut(at / KEYS)
            {
                *keys &= !(1 << (at % KEYS));
            }
            self.live.notes_removed(at);
        }
    }
}

/// What the channel note receiver (the `receiver` feature) asks of the state by a note's id:
/// its receiver knows a strike by its id where a caller of the public functions knows its
/// number too.
impl<Id: Copy + Eq + core::hash::Hash> PerNoteState<Id> {
    /// The Per-Note Pitch Bend sensitivity of each channel of the first Group.
    pub(crate) fn sensitivities(&self) -> [Semitones; CHANNELS] {
        core::array::from_fn(|channel| self.ranges[channel])
    }

    /// The stored values, for a checkpoint.
    pub(crate) fn stored(&self) -> &ValuePool {
        &self.values
    }

    /// Takes the values of `values`, which has the same room, and ends every note; the first
    /// Group's channels take `sensitivities`.
    pub(crate) fn pressure_ranges(&self) -> [Semitones; CHANNELS] {
        core::array::from_fn(|channel| self.pressure_ranges[channel])
    }

    pub(crate) fn restore(
        &mut self,
        values: &ValuePool,
        sensitivities: [Semitones; CHANNELS],
        pressure_ranges: [Semitones; CHANNELS],
    ) -> bool {
        if !self.values.copy_from(values) {
            return false;
        }
        self.end_all();
        self.ranges[..CHANNELS].copy_from_slice(&sensitivities);
        self.pressure_ranges[..CHANNELS].copy_from_slice(&pressure_ranges);
        true
    }

    /// What Note Number `note` of `address` was told of `which`.
    pub(crate) fn value(
        &self,
        address: Address,
        note: NoteNumber,
        which: PerNote,
    ) -> Option<ControlValue> {
        self.values.get(self.slot(address, note)?, which.id())
    }

    /// Everything Note Number `note` of `address` was told, in the order of [`PerNote`].
    pub(crate) fn values(
        &self,
        address: Address,
        note: NoteNumber,
    ) -> impl Iterator<Item = (PerNote, ControlValue)> + '_ {
        self.slot(address, note).into_iter().flat_map(|at| {
            self.values
                .iter(at)
                .filter_map(|(id, value)| Some((PerNote::from_id(id)?, value)))
        })
    }

    /// Drops what is stored of one channel: its values, its notes and its sensitivity back to
    /// the default.
    pub(crate) fn clear_channel(&mut self, address: Address) {
        let Some(channel) = self.channel_index(address) else {
            return;
        };
        self.end_channel(address);
        for at in channel * KEYS..(channel + 1) * KEYS {
            self.values.clear(at);
        }
        self.ranges[channel] = self.default_range;
        self.pressure_ranges[channel] = Semitones::new(0.0);
    }

    /// The Note Number note `id` of `address` was started on.
    pub(crate) fn note_number(&self, address: Address, id: Id) -> Option<NoteNumber> {
        let channel = self.channel_index(address)?;
        self.ids.find(id, |at| at / KEYS == channel).map(Self::key)
    }

    /// The channel of the first Group and the Note Number of note `id`, however many notes
    /// there are.
    pub(crate) fn place_of(&self, id: Id) -> Option<(MidiChannel, NoteNumber)> {
        let at = self.ids.find(id, |at| at < CHANNELS * KEYS)?;
        let channel = u8::try_from(at / KEYS).ok().and_then(MidiChannel::new)?;
        Some((channel, Self::key(at)))
    }

    /// The two parts of the pitch of note `id` that are its own, its [`key_pitch`] and its
    /// [`per_note_bend`].
    pub(crate) fn note_parts(
        &self,
        address: Address,
        note: NoteNumber,
        id: Id,
    ) -> Option<(Semitones, Semitones)> {
        let stored = self.live_note(address, note, id)?;
        let key = key_pitch(note, stored.own_pitch, stored.tuning);
        let kept = manager::kept(&self.places, stored);
        let combined = self.managers.pitch(address.channel.index(), kept);
        Some((key, per_note_bend(stored.bend) + combined))
    }

    /// The same two parts of a note of `note` that started now, with no tuning of its key.
    pub(crate) fn key_parts(&self, address: Address, note: NoteNumber) -> (Semitones, Semitones) {
        let none = Semitones::new(0.0);
        let Some(at) = self.slot(address, note) else {
            return (Semitones::new(f64::from(note.get())), none);
        };
        let own = self
            .values
            .get(
                at,
                PerNote::Registered(RegisteredPerNoteController::Pitch7_25).id(),
            )
            .map(|value| Pitch::from_q7_25(value.get()));
        let bend = self.slot_bend(at, address);
        let combined = self.managers.pitch(at / KEYS, None);
        (key_pitch(note, own, none), per_note_bend(bend) + combined)
    }

    /// Whether note `id` has left its key's values behind (Per-Note Management, Detach).
    pub(crate) fn is_detached(&self, address: Address, note: NoteNumber, id: Id) -> bool {
        self.live_note(address, note, id)
            .is_some_and(|stored| stored.detached)
    }

    /// The Poly Pressure note `id` has, at the minimum when it was told none, and what the
    /// Channel Pressure of its channel and Manager Channel give it, where it has a Manager.
    pub(crate) fn note_pressures(
        &self,
        address: Address,
        note: NoteNumber,
        id: Id,
    ) -> Option<(ControlValue, Option<ControlValue>)> {
        let at = self.slot(address, note)?;
        let entry = self.live_note(address, note, id)?;
        Some((
            self.own_pressure(at, entry),
            self.managed_pressure(at, entry),
        ))
    }

    fn live_note(&self, address: Address, note: NoteNumber, id: Id) -> Option<&Entry<Id>> {
        let at = self.slot(address, note)?;
        self.live
            .get(at)?
            .notes
            .iter()
            .flatten()
            .find(|stored| stored.id == id)
    }

    /// Every note of `address`'s channel that `is_down` does not answer for has had its Note
    /// Off.
    pub(crate) fn note_off_unless(&mut self, address: Address, is_down: impl Fn(Id) -> bool) {
        let Some(channel) = self.channel_index(address) else {
            return;
        };
        for at in channel * KEYS..(channel + 1) * KEYS {
            let ended = |entry: &Entry<Id>| entry.hold == Hold::Down && !is_down(entry.id);
            self.live.set_hold(at, ended, Hold::Sustained, |_| {});
        }
    }

    /// Note `id` of `address` has had its Note Off. A pedal may keep it: [`let_go`] says when
    /// nothing does.
    ///
    /// [`let_go`]: Self::let_go
    pub(crate) fn note_off(&mut self, address: Address, id: Id) {
        self.move_hold(address, id, |hold| hold == Hold::Down, Hold::Sustained);
    }

    /// Note `id` of `address` is let go: neither its key nor a pedal keeps it.
    pub(crate) fn let_go(&mut self, address: Address, id: Id) {
        self.move_hold(address, id, |hold| hold != Hold::LetGo, Hold::LetGo);
    }

    /// A pedal has caught note `id` of `address` again.
    pub(crate) fn recapture(&mut self, address: Address, id: Id) {
        self.move_hold(address, id, |hold| hold == Hold::LetGo, Hold::Sustained);
    }

    /// Gives `to` to the notes `id` of `address`'s channel whose hold `from` accepts, which `to`
    /// must not be.
    fn move_hold(&mut self, address: Address, id: Id, from: impl Fn(Hold) -> bool, to: Hold) {
        let Some(channel) = self.channel_index(address) else {
            return;
        };
        // An id is found by itself, so the channel's numbers are not walked. A caller may have
        // given it to notes of several numbers.
        while let Some(at) = self.ids.find(id, |at| {
            at / KEYS == channel && self.live.get(at).is_some_and(|live| live.has(id, &from))
        }) {
            let moved = |entry: &Entry<Id>| entry.id == id && from(entry.hold);
            self.live.set_hold(at, moved, to, |_| {});
        }
    }

    /// Every note of `address`'s channel has ended. The values stay.
    pub(crate) fn end_channel(&mut self, address: Address) {
        let Some(channel) = self.channel_index(address) else {
            return;
        };
        let first = channel * KEYS;
        for at in first..first + KEYS {
            let Some(live) = self.live.get_mut(at) else {
                continue;
            };
            for entry in live.notes.iter().flatten() {
                self.ids.remove(entry.id, at);
                self.places.free(entry.kept_at);
            }
            *live = Live::NONE;
            self.live.notes_removed(at);
        }
        if let Some(keys) = self.sounding.get_mut(channel) {
            *keys = 0;
        }
    }

    /// Every note has ended. The values and the sensitivities stay.
    pub(crate) fn end_all(&mut self) {
        self.live.clear();
        self.ids.clear();
        self.sounding = [0; CHANNELS];
        self.places.free_all();
    }
}

mod live;
pub(crate) mod manager;
#[cfg(test)]
pub(crate) mod tests;
