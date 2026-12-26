use alloc::vec;
use alloc::vec::Vec;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_units::{Bipolar, Losses, RoundFrom, Semitones};

use tutti_ump::Address;
use tutti_ump::function_block::GroupsSpanned;
use tutti_ump::midi2::{
    Attribute, BendValue, ChannelVoice, ControlValue, PerNoteManagement, Pitch,
    RegisteredPerNoteController,
};
use tutti_ump::reserved::MaybeReserved;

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

/// The number of per-note controllers a note number remembers.
///
/// M2-104 names 22 registered controllers and 256 assignable ones. A sender that moves more than
/// this many on one note loses the one set longest ago, which [`losses`](PerNoteState::losses)
/// counts. The pitch, the Per-Note Pitch Bend and the Poly Pressure are not among them: a number
/// always keeps those.
pub const NOTE_CONTROLS: usize = 8;

/// The number of notes of one note number that can still react to per-note messages.
///
/// This is the crate's bound, since section 7.4.5 sets none. A fifth started without an
/// [`end`](PerNoteState::end) drops the oldest. A Note Off and a Detach take notes oldest first,
/// so a released or detached note goes before any other.
pub const LIVE_NOTES: usize = 4;

/// The most events one call can return: one pitch for each note of a channel, or a new note with
/// all its stored values.
pub const MAX_EVENTS: usize = KEYS * LIVE_NOTES + NOTE_CONTROLS + 3;

/// A per-note knob and its value, as a note reads it (M2-104 section 7.4).
///
/// A knob that was never sent has no value, and the note's own default stands.
///
/// # Examples
///
/// Pressing harder on a pressed key is a [`Pressure`](Self::Pressure):
///
/// ```
/// # use tutti_ump::function_block::GroupsSpanned;
/// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
/// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
/// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
/// # use tutti_ump::tutti_units::Semitones;
/// # use tutti_ump::Address;
/// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
/// # let address = Address::from(MidiChannel::MIN);
/// # let note = NoteNumber::new(60).unwrap();
/// notes.start(address, note, Attribute::NoAttributeData, 1);
/// let harder = ChannelVoice::PolyPressure { note, value: ControlValue::MAX };
/// let control = NoteControl::Pressure(ControlValue::MAX);
/// assert_eq!(notes.receive(address, harder), [NoteEvent::Control { id: 1, note, control }]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteControl {
    /// The absolute pitch the note sounds at. It does not include the channel's Pitch Bend.
    ///
    /// See [`PerNoteState`] for how it is worked out. A note that is sent no `Pitch` sounds at its
    /// key, and after a [`Reset`](NoteEvent::Reset) it is its key's again.
    Pitch(Pitch),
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
/// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
/// # use tutti_ump::tutti_units::Semitones;
/// # use tutti_ump::Address;
/// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
/// # let address = Address::from(MidiChannel::MIN);
/// # let note = NoteNumber::new(60).unwrap();
/// let bend = ChannelVoice::PerNotePitchBend { note, value: BendValue::MAX };
/// assert!(notes.receive(address, bend).is_empty()); // nothing sounds yet
/// let pitch = Pitch::from(NoteNumber::new(108).unwrap()); // 60 + 48 semitones
/// assert_eq!(notes.start(address, note, Attribute::NoAttributeData, 1), [
///     NoteEvent::Started { id: 1, address, note },
///     NoteEvent::Control { id: 1, note, control: NoteControl::Pitch(pitch) },
/// ]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteEvent<Id> {
    /// A note started.
    ///
    /// The note number's stored values follow as [`Control`](Self::Control)s, in the order they
    /// were sent. Then comes its pitch, if it is not the key's.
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
    /// A note's knobs go back to their defaults, and the note keeps sounding.
    ///
    /// Its pitch is its key's again, and no [`NoteControl::Pitch`] follows. This comes from a
    /// Per-Note Management Reset.
    Reset {
        /// Your name for the note.
        id: Id,
    },
}

/// A controller of a note and the value it was last told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteValue {
    /// Registered Per-Note Controller #3.
    Pitch(Pitch),
    /// Per-Note Pitch Bend.
    Bend(BendValue),
    Pressure(ControlValue),
    /// A Registered Per-Note Controller other than #3 (which is [`NoteValue::Pitch`]).
    Registered(RegisteredPerNoteController, ControlValue),
    Assignable(u8, ControlValue),
}

impl NoteValue {
    /// A Registered Per-Note Controller's value: #3 is the pitch, its word Q7.25.
    fn registered(controller: RegisteredPerNoteController, value: ControlValue) -> Self {
        match controller {
            RegisteredPerNoteController::Pitch7_25 => Self::Pitch(Pitch::from_q7_25(value.get())),
            controller => Self::Registered(controller, value),
        }
    }

    /// What a note reads of it; the pitch and its bend are read through the
    /// sounding pitch, so they are none.
    fn note_control(self) -> Option<NoteControl> {
        match self {
            Self::Pitch(_) | Self::Bend(_) => None,
            Self::Pressure(value) => Some(NoteControl::Pressure(value)),
            Self::Registered(controller, value) => Some(NoteControl::Registered(controller, value)),
            Self::Assignable(index, value) => Some(NoteControl::Assignable(index, value)),
        }
    }
}

/// What a Note Number was last told.
///
/// The pitch, the Per-Note Pitch Bend and the Poly Pressure are messages of their own and keep
/// places of their own. The other controllers share a table, the most recent last.
#[derive(Debug, Clone, Copy)]
struct Values {
    pitch: Option<Pitch>,
    bend: Option<BendValue>,
    pressure: Option<ControlValue>,
    len: usize,
    set: [NoteValue; NOTE_CONTROLS],
}

impl Values {
    const NONE: Values = Values {
        pitch: None,
        bend: None,
        pressure: None,
        len: 0,
        set: [NoteValue::Pressure(ControlValue::MIN); NOTE_CONTROLS],
    };

    /// Records `value`. A controller new to a full table takes the place of the one set longest
    /// ago: whether one did.
    fn set_value(&mut self, value: NoteValue) -> bool {
        match value {
            NoteValue::Pitch(pitch) => self.pitch = Some(pitch),
            NoteValue::Bend(bend) => self.bend = Some(bend),
            NoteValue::Pressure(pressure) => self.pressure = Some(pressure),
            NoteValue::Registered(..) | NoteValue::Assignable(..) => {
                return self.set_control(value);
            }
        }
        false
    }

    fn set_control(&mut self, value: NoteValue) -> bool {
        let same = |stored: &NoteValue| match (*stored, value) {
            (NoteValue::Registered(left, _), NoteValue::Registered(right, _)) => left == right,
            (NoteValue::Assignable(left, _), NoteValue::Assignable(right, _)) => left == right,
            _ => false,
        };
        if let Some(stored) = self.set[..self.len].iter_mut().find(|stored| same(stored)) {
            *stored = value;
            return false;
        }
        let full = self.len == NOTE_CONTROLS;
        if full {
            self.set.copy_within(1.., 0);
            self.len -= 1;
        }
        self.set[self.len] = value;
        self.len += 1;
        full
    }

    /// What a note reads at its start beside its pitch.
    fn note_controls(&self) -> impl Iterator<Item = NoteControl> {
        let pressure = self.pressure.map(NoteControl::Pressure);
        let controls = self.set[..self.len]
            .iter()
            .filter_map(|value| value.note_control());
        pressure.into_iter().chain(controls)
    }
}

/// A note of a number, with the pitch it was told (`None`: its key's).
#[derive(Debug, Clone, Copy)]
struct Entry<Id> {
    id: Id,
    own_pitch: Option<Pitch>,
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
            .filter(|stored| !stored.detached)
            .map(|stored| stored.id)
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

    /// `id` is the newest. If the list is full the oldest goes: Note Offs and
    /// Detaches take notes oldest first, so it is the first released and the
    /// first detached. True when it had no Note Off yet, so a later Note Off
    /// cannot find it.
    fn push(&mut self, entry: Entry<Id>) -> bool {
        let mut lost = false;
        if self.notes.iter().all(Option::is_some) {
            lost = self.notes[0].is_some_and(|stored| !stored.released);
            self.remove_at(0);
        }
        if let Some(free) = self.notes.iter_mut().find(|stored| stored.is_none()) {
            *free = Some(entry);
        }
        lost
    }

    fn remove(&mut self, id: Id) {
        while let Some(at) = self
            .notes
            .iter()
            .position(|stored| stored.is_some_and(|stored| stored.id == id))
        {
            self.remove_at(at);
        }
    }

    /// The oldest note without a Note Off takes one.
    fn take_note_off(&mut self) -> Option<Id> {
        let entry = self
            .notes
            .iter_mut()
            .flatten()
            .find(|stored| !stored.released)?;
        entry.released = true;
        Some(entry.id)
    }

    fn detach(&mut self) {
        for entry in self.notes.iter_mut().flatten() {
            entry.detached = true;
        }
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
/// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
/// # use tutti_ump::tutti_units::Semitones;
/// # use tutti_ump::Address;
/// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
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
/// [`new`](Self::new) allocates a few hundred KiB for each Group (128 notes on 16 channels).
/// Nothing allocates after it.
///
/// It makes no sound and owns no voice (one sounding copy of a note). So an instrument and a
/// plugin host share one copy of the rules.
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
    /// clone would shrink it, and receiving must never grow it.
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
    /// Creates the state for `groups` Groups.
    ///
    /// Every channel's Per-Note Pitch Bend Sensitivity starts at `default_range` (section 7.4.13
    /// gives no default). This is the only call that allocates.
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
    /// use tutti_midi_receiver::PerNoteState;
    /// use tutti_ump::Address;
    /// use tutti_ump::tutti_units::Semitones;
    ///
    /// let one = GroupsSpanned::new(1).unwrap();
    /// let mut notes = PerNoteState::<u32>::new(one, Semitones::new(48.0));
    /// let note = NoteNumber::new(60).unwrap();
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// assert!(!notes.start(address, note, Attribute::NoAttributeData, 1).is_empty());
    /// // The second Group is past what was asked for.
    /// let second = Address { group: Group::new(1).unwrap(), ..address };
    /// assert!(notes.start(second, note, Attribute::NoAttributeData, 2).is_empty());
    /// ```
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

    /// Returns how much was pushed out by the bounds [`NOTE_CONTROLS`] and [`LIVE_NOTES`].
    ///
    /// A controller value pushed out of a full note number is [counted](Losses::evicted). So is a
    /// note pushed out before its Note Off, which can then never find it. A released note pushed
    /// out is not: its Note Off has been matched.
    ///
    /// The count only grows, and [`clear`](Self::clear) keeps it.
    ///
    /// # Examples
    ///
    /// A fifth note on one key pushes out the first:
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// use tutti_ump::tutti_units::Losses;
    ///
    /// for id in 0..5 {
    ///     notes.start(address, note, Attribute::NoAttributeData, id);
    /// }
    /// assert_eq!(notes.losses(), Losses::evicted(1));
    /// ```
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.losses
    }

    /// Drops everything stored: values, notes and sensitivities (back to the default).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// let bend = ChannelVoice::PerNotePitchBend { note, value: BendValue::MAX };
    /// notes.receive(address, bend);
    /// notes.clear();
    /// // The bend is gone, so only the start is reported.
    /// assert_eq!(notes.start(address, note, Attribute::NoAttributeData, 1).len(), 1);
    /// ```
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
    /// A Per-Note Management Reset:
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// use tutti_ump::midi2::PerNoteManagement;
    ///
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// let reset = PerNoteManagement::Reset.voice(note);
    /// assert_eq!(notes.receive(address, reset), [NoteEvent::Reset { id: 1 }]);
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
            } => self.set_note_value(address, note, NoteValue::registered(controller, value)),
            ChannelVoice::AssignablePerNoteController {
                note,
                controller,
                value,
            } => self.set_note_value(address, note, NoteValue::Assignable(controller, value)),
            ChannelVoice::PerNotePitchBend { note, value } => {
                self.set_note_value(address, note, NoteValue::Bend(value));
            }
            ChannelVoice::PolyPressure { note, value } => {
                self.set_note_value(address, note, NoteValue::Pressure(value));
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
    /// calls it for the new key too. The answer is [`NoteEvent::Started`], then the number's stored
    /// values, then the pitch if the `attribute` or a bend gives one.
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
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// let flat = Semitones::new(-0.5);
    /// assert_eq!(notes.start_tuned(address, note, Attribute::NoAttributeData, flat, 1).len(), 1);
    /// let up = ChannelVoice::PerNotePitchBend { note, value: BendValue::MAX };
    /// let pitch = Pitch::from(note).offset_by(Semitones::new(47.5));
    /// let control = NoteControl::Pitch(pitch);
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
        let values = self.values[at];
        // The attribute overrides what the number has, for this note alone.
        let own_pitch = attribute.pitch().or(values.pitch);
        let bend = self.slot_bend(at, address);
        let evicted = self.live[at].push(Entry {
            id,
            own_pitch,
            tuning,
            bend,
            released: false,
            detached: false,
        });
        self.losses += Losses::evicted(u64::from(evicted));
        self.out.push(NoteEvent::Started { id, address, note });
        for control in values.note_controls() {
            self.out.push(NoteEvent::Control { id, note, control });
        }
        // A note told nothing sounds at its tuned key, which is the
        // instrument's own default: no event.
        let now = sounding(note, own_pitch, tuning, bend);
        if now != sounding(note, None, tuning, None) {
            let control = NoteControl::Pitch(now);
            self.out.push(NoteEvent::Control { id, note, control });
        }
        &self.out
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
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// // Not bent: nothing to report.
    /// assert!(notes.retune(address, note, 1, Semitones::new(0.5)).is_empty());
    /// notes.receive(address, ChannelVoice::PerNotePitchBend { note, value: BendValue::CENTER });
    /// let control = NoteControl::Pitch(Pitch::from(note).offset_by(Semitones::new(-0.5)));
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
        if let Some(entry) = self.live[at].note_mut(id)
            && entry.tuning != tuning
        {
            entry.tuning = tuning;
            if entry.own_pitch.is_none() && entry.bend.is_some() {
                let control = NoteControl::Pitch(sounding(note, None, tuning, entry.bend));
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
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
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
        self.live[at].take_note_off()
    }

    /// The number's stored Per-Note Pitch Bend over the channel's sensitivity.
    fn slot_bend(&self, at: usize, address: Address) -> Option<Semitones> {
        let range = self
            .channel_index(address)
            .map_or(self.default_range, |channel| self.ranges[channel]);
        self.values[at]
            .bend
            .map(|value| range * Bipolar::round_from(value).get())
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
    fn set_note_value(&mut self, address: Address, note: NoteNumber, value: NoteValue) {
        let Some(at) = self.slot(address, note) else {
            return;
        };
        let evicted = self.values[at].set_value(value);
        self.losses += Losses::evicted(u64::from(evicted));
        match value {
            NoteValue::Pitch(pitch) => self.live[at].set_pitch_of_all(pitch),
            NoteValue::Bend(_) => {}
            _ => {
                let Some(control) = value.note_control() else {
                    return;
                };
                for id in self.live[at].responding() {
                    self.out.push(NoteEvent::Control { id, note, control });
                }
                return;
            }
        }
        self.send_pitches(at, address);
    }

    /// Each live note of slot `at` is told its sounding pitch.
    fn send_pitches(&mut self, at: usize, address: Address) {
        let note = Self::key(at);
        let bend = self.slot_bend(at, address);
        for entry in self.live[at].responding_mut() {
            entry.bend = bend;
            let control = NoteControl::Pitch(sounding(note, entry.own_pitch, entry.tuning, bend));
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
            if self.values[at].bend.is_some() {
                self.send_pitches(at, address);
            }
        }
    }

    /// Sets the key pressure of every note of `address`'s channel to zero, and reports it.
    ///
    /// This is what Reset All Controllers does to key pressure (RP-015). The other per-note
    /// controllers stay (M2-104 Appendix B.2). Only numbers whose stored pressure is not zero are
    /// changed. The events are valid until the next call.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::function_block::GroupsSpanned;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Pitch};
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// notes.receive(address, ChannelVoice::PolyPressure { note, value: ControlValue::MAX });
    /// let control = NoteControl::Pressure(ControlValue::MIN);
    /// assert_eq!(notes.reset_pressure(address), [NoteEvent::Control { id: 1, note, control }]);
    /// ```
    pub fn reset_pressure(&mut self, address: Address) -> &[NoteEvent<Id>] {
        self.out.clear();
        let Some(channel) = self.channel_index(address) else {
            return &self.out;
        };
        for (key, number) in (0..).map_while(NoteNumber::new).enumerate() {
            let at = channel * KEYS + key;
            if self.values[at]
                .pressure
                .is_some_and(|value| value != ControlValue::MIN)
            {
                self.set_note_value(address, number, NoteValue::Pressure(ControlValue::MIN));
            }
        }
        &self.out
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
    /// # use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteState};
    /// # use tutti_ump::tutti_units::Semitones;
    /// # use tutti_ump::Address;
    /// # let mut notes = PerNoteState::<u32>::new(GroupsSpanned::new(1).unwrap(), Semitones::new(48.0));
    /// # let address = Address::from(MidiChannel::MIN);
    /// # let note = NoteNumber::new(60).unwrap();
    /// notes.start(address, note, Attribute::NoAttributeData, 1);
    /// notes.start(address, note, Attribute::NoAttributeData, 2);
    /// notes.end(address, note, 1);
    /// let press = ChannelVoice::PolyPressure { note, value: ControlValue::MAX };
    /// assert_eq!(notes.receive(address, press).len(), 1);
    /// ```
    pub fn end(&mut self, address: Address, note: NoteNumber, id: Id) {
        if let Some(at) = self.slot(address, note) {
            self.live[at].remove(id);
        }
    }
}

/// What the channel note receiver (the `receiver` feature) asks of the state by a note's id:
/// its receiver knows a strike by its id where a caller of the public functions knows its
/// number too.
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
        self.channel_slots_mut(address).fill(Live::NONE);
        self.values[channel * KEYS..(channel + 1) * KEYS].fill(Values::NONE);
        self.ranges[channel] = self.default_range;
    }

    /// The numbers of `address`'s channel, or none for a Group the state is not sized for.
    fn channel_slots_mut(&mut self, address: Address) -> &mut [Live<Id>] {
        match self.channel_index(address) {
            Some(channel) => &mut self.live[channel * KEYS..(channel + 1) * KEYS],
            None => &mut [],
        }
    }

    /// The Note Number note `id` of `address` was started on.
    pub(crate) fn note_number(&self, address: Address, id: Id) -> Option<NoteNumber> {
        let channel = self.channel_index(address)?;
        (channel * KEYS..(channel + 1) * KEYS)
            .find(|&at| {
                self.live[at]
                    .notes
                    .iter()
                    .flatten()
                    .any(|stored| stored.id == id)
            })
            .map(Self::key)
    }

    /// The pitch note `id` of `note` on `address` sounds at, without the channel's Pitch Bend
    /// and Channel Tuning.
    pub(crate) fn pitch(&self, address: Address, note: NoteNumber, id: Id) -> Option<Pitch> {
        let stored = self.live_note(address, note, id)?;
        Some(sounding(note, stored.own_pitch, stored.tuning, stored.bend))
    }

    /// The [`key_pitch`] of note `id`.
    pub(crate) fn key_pitch(
        &self,
        address: Address,
        note: NoteNumber,
        id: Id,
    ) -> Option<Semitones> {
        let stored = self.live_note(address, note, id)?;
        Some(key_pitch(note, stored.own_pitch, stored.tuning))
    }

    /// The [`per_note_bend`] of note `id`.
    pub(crate) fn per_note_bend(
        &self,
        address: Address,
        note: NoteNumber,
        id: Id,
    ) -> Option<Semitones> {
        let stored = self.live_note(address, note, id)?;
        Some(per_note_bend(stored.bend))
    }

    fn live_note(&self, address: Address, note: NoteNumber, id: Id) -> Option<&Entry<Id>> {
        let at = self.slot(address, note)?;
        self.live[at]
            .notes
            .iter()
            .flatten()
            .find(|stored| stored.id == id)
    }

    /// Every note of `address`'s channel that `is_down` does not answer for has had its Note
    /// Off.
    pub(crate) fn release_unless(&mut self, address: Address, is_down: impl Fn(Id) -> bool) {
        for live in self.channel_slots_mut(address) {
            for entry in live.notes.iter_mut().flatten() {
                entry.released |= !is_down(entry.id);
            }
        }
    }

    /// Note `id` of `address` has had its Note Off.
    pub(crate) fn release(&mut self, address: Address, id: Id) {
        for live in self.channel_slots_mut(address) {
            if let Some(entry) = live.note_mut(id) {
                entry.released = true;
            }
        }
    }

    /// Every note of `address`'s channel has ended. The values stay.
    pub(crate) fn end_channel(&mut self, address: Address) {
        self.channel_slots_mut(address).fill(Live::NONE);
    }

    /// Every note has ended. The values and the sensitivities stay.
    pub(crate) fn end_all(&mut self) {
        self.live.fill(Live::NONE);
    }
}

#[cfg(test)]
mod tests;
