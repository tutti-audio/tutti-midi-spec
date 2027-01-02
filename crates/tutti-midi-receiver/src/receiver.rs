use alloc::vec::Vec;

use crate::reset_list::{SettingKind, SettingRule};
use crate::system::System;
use alloc::boxed::Box;
use core::num::NonZeroUsize;
use tutti_midi_set::Set;
use tutti_midi1::channel_mode::NumberOfChannels;
use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::{ControllerNumber, SWITCH_CONTROLLERS, Stop};
use tutti_midi1::parameter_number::{
    DataEntry, DataStep, Nrpn, PitchBendSensitivity, Rpn, three_dimensional_sound,
};
use tutti_midi1::receiver as midi1;
use tutti_midi1::receiver::ModeSettings;
use tutti_midi1::system::Common;
use tutti_midi1::{MidiChannel, U7};
use tutti_units::{Bipolar, Losses, Normalized, RoundFrom, Semitones};

use crate::items::{ChannelItem, ChannelValue, DataController, Generator, ItemSet};
use crate::parameter::{Item, Parameter, ParameterCapacity};
use crate::per_note::manager::{ChannelReading, ChannelValues};
use crate::per_note::{
    MAX_EVENTS, NoteControl, NoteEvent, PerNote, PerNoteCapacity, PerNoteState, sensitivity_data,
};
use crate::pool::ValuePool;
use crate::put_backs::{PutBack, PutBacks};
use crate::reset_list::{ResetLists, Rule};
use crate::settings::{Changed, Channel, ChannelSettings, keeps_no_value};
use crate::soundfont_selector::Selector;
use tutti_ump::function_block::GroupsSpanned;
use tutti_ump::midi2::{
    Attribute, ChannelVoice, ControlValue, RegisteredPerNoteController, Velocity,
};
use tutti_ump::soundfont_nrpn;
use tutti_ump::translation::{Translator, TranslatorChannel};
use tutti_ump::{Address, Group, Message, Ump};

mod chase;
mod report;
mod wire;

pub use chase::{ChaseCursor, ChaseRecord};
pub use report::{
    ChannelKind, NoteKind, ReportAmount, ReportCursor, ReportKinds, ReportRequest, ReportState,
    SystemKind,
};

/// The controllers with a value of their own that translation does not send on as a Control
/// Change: the High Resolution Velocity Prefix, and Data Increment and Decrement where a
/// parameter is selected.
const TAKEN_UP: [ControllerNumber; 3] = [
    ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX,
    ControllerNumber::DATA_INCREMENT,
    ControllerNumber::DATA_DECREMENT,
];

/// Whether what `controller` was sent is read back by its number only: the Translator or a data
/// step takes it up, or the channel keeps no value of it.
fn read_back_by_number(controller: ControllerNumber) -> bool {
    keeps_no_value(controller) || TAKEN_UP.contains(&controller)
}

const SELECTS: [ControllerNumber; 4] = [
    ControllerNumber::NRPN_LSB,
    ControllerNumber::NRPN_MSB,
    ControllerNumber::RPN_LSB,
    ControllerNumber::RPN_MSB,
];

/// What a Note On or Note Off says besides the note number (M2-104 sections 7.4.1 and 7.4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteData {
    /// How hard the key was struck or let go, in 16 bits.
    pub velocity: Velocity,
    /// The attribute type and data (section 7.4.14).
    pub attribute: Attribute,
}

/// The settings a [`Receiver`] is built with.
///
/// # Examples
///
/// See the [crate's quick start](crate#quick-start), which builds one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// The note rules: how many notes to keep, Basic Channels, mono and pedals.
    pub channel_notes: midi1::Config,
    /// What each channel starts with, and returns to on a reset.
    pub start: ChannelSettings,
    /// How many [`Parameter`]s the channels keep between them.
    pub parameters: ParameterCapacity,
    /// How many per-note values the Note Numbers keep between them ([`PerNote`]).
    pub per_note_values: PerNoteCapacity,
    /// Whether MIDI 1.0 input changes non-registered parameters (NRPNs), SoundFont's among them.
    ///
    /// Off at first: two makers may use one number for different things, so MIDI 1.0 asks for
    /// NRPNs to stay off until the user turns them on. MIDI 2.0 Assignable Controllers are read
    /// either way.
    pub reads_nrpn: bool,
    /// The channels that take Channel Coarse Tuning (RPN 2): all of them at first.
    ///
    /// On any other channel its coarse tuning stays at 0: the message changes nothing, a
    /// [start](Self::start) or a reset list that names a value gives none, and a chase writes
    /// none. A DLS Level 1 device leaves out Channel 10 (DLS 1.1 p.16).
    pub coarse_tuning_channels: Set<MidiChannel>,
}

impl Config {
    /// Creates the configuration from those two values.
    ///
    /// See the example on [crate's quick start](crate#quick-start).
    #[must_use]
    pub const fn new(channel_notes: midi1::Config, start: ChannelSettings) -> Self {
        Self {
            channel_notes,
            start,
            parameters: ParameterCapacity::DEFAULT,
            per_note_values: PerNoteCapacity::DEFAULT,
            reads_nrpn: false,
            coarse_tuning_channels: Set::ALL,
        }
    }

    /// Takes the coarse tuning out of `settings` where `channel` takes none.
    fn leave_out_coarse_tuning(&self, channel: MidiChannel, settings: &mut ChannelSettings) {
        if !self.coarse_tuning_channels.contains(channel) {
            settings.clear_coarse_tuning();
        }
    }

    /// [`start`](Self::start) as each channel takes it.
    fn starts(&self) -> [ChannelSettings; 16] {
        let mut starts = [self.start; 16];
        for (start, channel) in starts.iter_mut().zip(MidiChannel::all()) {
            self.leave_out_coarse_tuning(channel, start);
        }
        starts
    }

    /// Returns the most messages [`Receiver::chase`] writes.
    ///
    /// For each channel that is the [`ChannelSettings`]'s, which count the pedals and switches,
    /// plus two Mode messages, a Portamento Control and the Per-Note Pitch Bend Sensitivity, and
    /// then one for each [`Parameter`] and each per-note value there is room for. A chase to
    /// an instrument with an unknown start can send each channel a Reset All Controllers and
    /// each of its 128 notes a Per-Note Management message besides.
    ///
    /// See the example on [`Receiver::chase`].
    #[must_use]
    pub const fn chase_messages(&self) -> usize {
        // To an instrument with an unknown start, a Reset All Controllers for each channel and
        // a Per-Note Management for each of its notes too.
        16 * (ChannelSettings::CHASE_MESSAGES + 3 + 1 + 128)
            + self.parameters.get() as usize
            + self.per_note_values.get() as usize
    }

    /// Returns the most events one call of a [`Receiver`] can report, to size a buffer you copy
    /// them into.
    ///
    /// It is the note rules'
    /// ([`midi1::receiver::Config::max_events`](tutti_midi1::receiver::Config::max_events)), one
    /// channel pitch, the per-note state's ([`MAX_EVENTS`]) and an [`Event::SoundOff`] for each
    /// channel.
    #[must_use]
    pub const fn max_events(&self) -> usize {
        // A Manager Channel's message moves the pitch, pressure and third dimension of its
        // Member Channels' notes.
        self.channel_notes.max_events() + 1 + MAX_EVENTS + 16 + 3 * self.channel_notes.notes.get()
    }
}

/// What you should do, as [`Receiver::next_event`] gives it, here and from a receiver over
/// this one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// Start, move, release or stop a note. A start carries the [`NoteStart`], a release the
    /// [`NoteData`] of its Note Off.
    Note(midi1::Event<Id, NoteStart, NoteData>),
    /// A value of one note changed: a [`NoteEvent`] such as [`NoteEvent::Control`] or
    /// [`NoteEvent::Cleared`].
    ///
    /// A [`NoteControl::Pitch`] is the note's own parts of its
    /// [`NotePitch`], without its channel's. Nothing of this follows a start: the
    /// [`NoteStart`] has its pitch and pressure, and [`Receiver::note_values`] reads the rest.
    PerNote(NoteEvent<Id>),
    /// The two parts of the pitch of every note of a channel that are the channel's changed.
    ChannelPitch {
        /// The channel.
        channel: MidiChannel,
        /// [`NotePitch::channel_tuning`].
        channel_tuning: Semitones,
        /// [`NotePitch::channel_bend`].
        channel_bend: Semitones,
    },
    /// The note `id` moved with no new attack: the tuning of its key changed, or your
    /// [`Receiver::retune`].
    Retune {
        /// The note.
        id: Id,
        /// Its [`NotePitch::key`].
        key: Semitones,
    },
    /// Every sound of a channel is over, also one that is no note of the receiver, such as a
    /// release sample: cut them all at once.
    ///
    /// All Sound Off sends it for its channel, and so do [`Receiver::clear_channel`], and
    /// [`Receiver::restore`] and [`Receiver::reset`] for every channel. The notes' own
    /// [`Stop`](midi1::Event::Stop)s come before it. It is sent whether the channel sounds or
    /// not, since the receiver cannot know your own sounds.
    /// [`Receiver::turn_voices_off`] releases its notes and sends none.
    SoundOff {
        /// The channel.
        channel: MidiChannel,
    },
}

/// The pedals [`Receiver::turn_voices_off`] lifted: for each, the channels whose setting of it
/// read on and now reads off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LiftedPedals {
    /// The channels whose damper pedal (CC 64) came up.
    pub damper: Set<MidiChannel>,
    /// The channels whose sostenuto pedal (CC 66) came up.
    pub sostenuto: Set<MidiChannel>,
}

/// What changed, taken by [`Receiver::take_changes`].
///
/// It builds up over every message and call since the last take, so [`channels`](Self::channels) and
/// [`controllers`](Self::controllers) together do not say which controller was told on which
/// channel. Take the changes after each message where you need the pair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Changes {
    /// The channels whose values a message was read for, and each whose setting a message or a
    /// call moved.
    pub channels: Set<MidiChannel>,
    /// The items of those channels whose value was set or changed. Read the new values from
    /// [`Receiver::items`], and recompute only what these feed.
    pub items: ItemSet,
    /// The Control Change numbers told, whether or not the value changed: each one received,
    /// and each a Reset All Controllers returned.
    pub controllers: Set<ControllerNumber>,
    /// The channels where a [`Parameter`] was given a value, read with
    /// [`Receiver::parameter`].
    pub parameters: Set<MidiChannel>,
}

/// The pressures of a note, each by where it comes from
/// ([`Receiver::note_pressure_parts`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NotePressureParts {
    /// The channel the note is on.
    pub channel: MidiChannel,
    /// Its channel's Channel Pressure, and with a [Manager Channel](Receiver::set_manager) the
    /// larger of that and the Manager's.
    pub channel_pressure: ControlValue,
    /// Its Poly Pressure, at the minimum when it was told none.
    pub poly_pressure: ControlValue,
}

/// Where a note sounds, in the four parts a message can change one of.
///
/// An event about pitch replaces whole parts, so a listener that writes each into what it
/// keeps of a note has the note's pitch: [`sum`](Self::sum) of the four.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::NotePitch;
/// use tutti_units::Semitones;
///
/// let pitch = NotePitch {
///     key: Semitones::new(60.0),
///     per_note_bend: Semitones::new(0.5),
///     channel_tuning: Semitones::new(0.25),
///     channel_bend: Semitones::new(-2.0),
/// };
/// assert_eq!(pitch.sum(), Semitones::new(58.75));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotePitch {
    /// Where the note sounds before any bend, as a note number: the pitch it was given
    /// (Registered Per-Note Controller #3, Pitch 7.25, or the Note On's Attribute Pitch 7.9),
    /// else its note number moved by the tuning of its key, such as a scale or a tuning
    /// program of the MIDI Tuning Standard. A given pitch stands for key and tuning both
    /// (M2-104 sections 7.4.15.2 and 7.4.15.3).
    pub key: Semitones,
    /// Everything that bends this note alone, summed: its Per-Note Pitch Bend over the
    /// channel's sensitivity for it (RPN 00/07), and its share of the Pitch Control of its
    /// Poly Pressure (CA-022).
    pub per_note_bend: Semitones,
    /// What tunes the whole channel: its Channel Tuning (RPN 00/01 and 00/02), the Master
    /// Fine and Coarse Tuning (CA-025) and the Pitch Control of its routings.
    pub channel_tuning: Semitones,
    /// The channel's Pitch Bend over its sensitivity. 0 for a note of a channel with a
    /// [Manager Channel](Receiver::set_manager), which has it in
    /// [`per_note_bend`](Self::per_note_bend).
    pub channel_bend: Semitones,
}

impl NotePitch {
    /// Returns the pitch the note sounds at: the four parts together.
    #[must_use]
    pub fn sum(self) -> Semitones {
        self.key + self.per_note_bend + self.channel_tuning + self.channel_bend
    }
}

/// A Control Change 74 that a Controller Destination Setting routes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoutedTimbre {
    /// The Pitch Control it adds at full position.
    pub pitch_at_full: Semitones,
    /// Where the controller is.
    pub position: ControlValue,
}

/// What a note starts with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteStart {
    /// Its velocity.
    pub velocity: Velocity,
    /// Its Note On's attribute.
    pub attribute: Attribute,
    /// Where it sounds.
    pub pitch: NotePitch,
    /// How hard its key is already pressed (a Poly Pressure that came before it).
    pub pressure: ControlValue,
}

/// The per-note state and what a call reports.
#[derive(Debug)]
struct Output<Id> {
    /// Sized for one Group, which it keeps as the first: the receiver is one Group's.
    per_note: PerNoteState<Id>,
    out: Vec<Event<Id>>,
    /// How many of `out` [`Receiver::next_event`] has given.
    given: usize,
    /// What changed since the last [`Receiver::take_changes`].
    changes: Changes,
}

impl<Id: Copy + Eq + core::hash::Hash> Output<Id> {
    /// Starts a new list of events.
    fn begin(&mut self) {
        self.out.clear();
        self.given = 0;
    }

    fn end(&mut self, channel: MidiChannel, id: Id) -> bool {
        let address = Address::from(channel);
        let Some(number) = self.per_note.note_number(address, id) else {
            return false;
        };
        self.per_note.end(address, number, id);
        true
    }

    fn push_per_note(&mut self, events: impl Fn(&mut PerNoteState<Id>) -> &[NoteEvent<Id>]) {
        let events = events(&mut self.per_note);
        self.out
            .extend(events.iter().map(|&event| Event::PerNote(event)));
    }

    /// The address of the note `id`, if the per-note state has it.
    fn address(&self, id: Id) -> Option<Address> {
        let (channel, _) = self.per_note.place_of(id)?;
        Some(Address::from(channel))
    }

    /// Reports the channel note receiver's `events` of a message read on `channel`, and keeps
    /// the per-note state to the notes they leave sounding.
    fn push_notes(
        &mut self,
        channel: MidiChannel,
        events: &[midi1::Event<Id, NoteData>],
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        let address = Address::from(channel);
        // Several notes may move to one, which starts once.
        let mut started: Option<(Id, NoteStart)> = None;
        for &event in events {
            let note = match event {
                midi1::Event::Start(note) => note,
                // What `from` sounded may still be fading: it follows its number until the
                // caller ends it (section 7.4.5). It has no sound to lose track of.
                midi1::Event::Retarget { from, to } | midi1::Event::Retrigger { from, to } => {
                    self.per_note.let_go(address, from);
                    to
                }
                midi1::Event::Release { id, data } => {
                    self.out
                        .push(Event::Note(midi1::Event::Release { id, data }));
                    // A mode message lets go of notes of other channels than the one it is
                    // read on.
                    let at = self.address(id).unwrap_or(address);
                    self.per_note.let_go(at, id);
                    continue;
                }
                midi1::Event::Stop(id) => {
                    self.out.push(Event::Note(midi1::Event::Stop(id)));
                    // A full receiver may stop a note of another channel.
                    if !self.end(channel, id) {
                        MidiChannel::all().any(|channel| self.end(channel, id));
                    }
                    continue;
                }
                midi1::Event::Recapture(id) => {
                    self.out.push(Event::Note(midi1::Event::Recapture(id)));
                    let at = self.address(id).unwrap_or(address);
                    self.per_note.recapture(at, id);
                    continue;
                }
            };
            if let Some((id, start)) = started
                && id == note.id
            {
                self.out.push(Event::Note(with_start(event, start)));
                continue;
            }
            // A key that returns is the same strike: it is kept once.
            self.per_note.end(address, note.key, note.id);
            let offset = tuning(note.channel, note.key);
            let per_note =
                self.per_note
                    .start_tuned(address, note.key, note.data.attribute, offset, note.id);
            // A note put out to make room is told before the start that needs it.
            let dropped = per_note
                .iter()
                .take_while(|event| matches!(event, NoteEvent::Dropped { .. }));
            self.out.extend(dropped.map(|&event| Event::PerNote(event)));
            let pressure = per_note
                .iter()
                .find_map(|event| match event {
                    NoteEvent::Control {
                        control: NoteControl::Pressure(value),
                        ..
                    } => Some(*value),
                    _ => None,
                })
                .unwrap_or(ControlValue::MIN);
            let pressure = self
                .per_note
                .note_combined(address, note.key, note.id)
                .map_or(pressure, |combined| pressure.max(combined.pressure));
            let (key, per_note_bend) = self
                .per_note
                .note_parts(address, note.key, note.id)
                .unwrap_or_else(|| self.per_note.key_parts(address, note.key));
            let start = NoteStart {
                velocity: note.data.velocity,
                attribute: note.data.attribute,
                pitch: NotePitch {
                    key,
                    per_note_bend,
                    // [`Receiver::apply_notes`] gives a start its channel's parts.
                    channel_tuning: Semitones::new(0.0),
                    channel_bend: Semitones::new(0.0),
                },
                pressure,
            };
            started = Some((note.id, start));
            self.out.push(Event::Note(with_start(event, start)));
        }
    }
}

/// `event`, which starts or moves to a note, with what that note starts with.
fn with_start<Id: Copy>(
    event: midi1::Event<Id, NoteData>,
    start: NoteStart,
) -> midi1::Event<Id, NoteStart, NoteData> {
    let note = |of: midi1::Note<Id, NoteData>| midi1::Note {
        id: of.id,
        channel: of.channel,
        key: of.key,
        data: start,
        glide_from: of.glide_from,
        portamento_source: of.portamento_source,
    };
    match event {
        midi1::Event::Start(of) => midi1::Event::Start(note(of)),
        midi1::Event::Retarget { from, to } => midi1::Event::Retarget { from, to: note(to) },
        midi1::Event::Retrigger { from, to } => midi1::Event::Retrigger { from, to: note(to) },
        midi1::Event::Release { id, data } => midi1::Event::Release { id, data },
        midi1::Event::Stop(id) => midi1::Event::Stop(id),
        midi1::Event::Recapture(id) => midi1::Event::Recapture(id),
    }
}

/// The message that gives Note Number `note` the value `value` of `which`.
/// Everything a [`Receiver`] has been told apart from its notes: a snapshot of one, from
/// [`Receiver::checkpoint`], or the record of what a target was sent.
///
/// It has each channel's [`ChannelSettings`], pedals, switches, mode and Per-Note Pitch Bend
/// Sensitivity, the parameters, the per-note values of each Note Number, the Master Tuning, the
/// Pitch Control, and where the MIDI 1.0 input stands ([`ParserState`]). Its size depends on the
/// receiver's [`Config::parameters`] and [`Config::per_note_values`].
///
/// As a record it follows what you send a target: give each message to
/// [`record_sent`](Self::record_sent), and let [`Receiver::chase_paced`] write what it lacks. It
/// reads a message as a receiver does, without the notes. The [`ResetLists`] are no part of a
/// snapshot: which Profiles are on is set by the caller, as the [`Config`] is, so a record is
/// given its target's with [`set_reset_lists`](Self::set_reset_lists).
///
/// Where it must be taken without allocating, make one first with [`new`](Self::new) and write
/// into it with [`Receiver::checkpoint_into`].
#[derive(Clone, Debug)]
pub struct Checkpoint {
    /// A receiver that keeps no note, so that a message is read in one place.
    record: Box<Receiver<u8>>,
}

impl PartialEq for Checkpoint {
    fn eq(&self, other: &Self) -> bool {
        // Every field is named, so that a new one does not compile until it is placed here.
        let Receiver {
            group: _,
            config,
            notes,
            channels,
            starts: _,
            own_starts: _,
            moved,
            stated,
            // How it came to be so, which no value of it shows.
            put_backs: _,
            notes_reset,
            start_modes: _,
            master_tuning,
            master_tuned,
            pitch_control,
            pressure_at_full,
            routed_timbre,
            translator: _,
            soundfont: _,
            reset_lists: _,
            parameters,
            is_start_unknown,
            refused: _,
            system,
            output,
        } = &*self.record;
        let Output {
            per_note,
            out: _,
            given: _,
            changes: _,
        } = output;
        let that = &*other.record;
        notes.checkpoint() == that.notes.checkpoint()
            && *channels == that.channels
            && self.record.starts_alike(that) == Set::from_iter(MidiChannel::all())
            && *moved == that.moved
            && *stated == that.stated
            && *notes_reset == that.notes_reset
            && *is_start_unknown == that.is_start_unknown
            && *master_tuning == that.master_tuning
            && *master_tuned == that.master_tuned
            && *pitch_control == that.pitch_control
            && *pressure_at_full == that.pressure_at_full
            && *routed_timbre == that.routed_timbre
            && *system == that.system
            // The translator and the SoundFont selections, as this record's Group reads them.
            && self.record.parser_state() == that.parser_state()
            && *parameters == that.parameters
            && per_note.stored() == that.output.per_note.stored()
            && per_note.pressure_ranges() == that.output.per_note.pressure_ranges()
            && config.parameters == that.config.parameters
            && config.per_note_values == that.config.per_note_values
    }
}

impl Checkpoint {
    /// Makes this the record of a target that was just reset: what [`new`](Self::new) makes,
    /// in the room it already has. It does not allocate. The Reset All Controllers lists set
    /// with [`set_reset_lists`](Self::set_reset_lists), which no message changes, stay, and so
    /// does the count of [`losses`](Self::losses).
    ///
    /// What [`set_start`](Self::set_start) said is lost with it: say it again afterwards.
    ///
    /// For a target that others have sent to since, which may stand anywhere, call
    /// [`forget_instrument`](Self::forget_instrument) in its place.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver::{Checkpoint, Config};
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    ///
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// sent.record_sent(MidiChannel::MIN, ChannelVoice::control_change(volume, ControlValue::MIN));
    /// assert_ne!(sent, Checkpoint::new(config));
    /// sent.reset();
    /// assert_eq!(sent, Checkpoint::new(config));
    /// ```
    pub fn reset(&mut self) {
        // What the target has had stays had.
        let had = self.record.put_backs;
        self.record.reset();
        self.record.put_backs = had;
        self.record.output.begin();
    }

    /// Forgets all the target was sent, as something else may have sent to it since: the record
    /// is then that of [`for_unknown_instrument`](Self::for_unknown_instrument), and the next
    /// chase writes all the source was told. It allocates nothing.
    ///
    /// The configuration, what [`set_reset_lists`](Self::set_reset_lists) set and the
    /// [losses](Self::losses) stay, as [`reset`](Self::reset) keeps them. Unlike `reset`, it
    /// also forgets how many messages that put values back the target was sent, so those are
    /// sent again. Begin a new [`ChaseCursor`] for the next chase.
    ///
    /// What the record held of the target is gone, so a
    /// [chase to the start](Receiver::chase_to_start_paced) has nothing of it to return. Where
    /// only one channel changed, [`forget_channel`](Self::forget_channel) keeps the rest.
    ///
    /// What [`set_start`](Self::set_start) said is lost with it: say it again afterwards.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{Checkpoint, Config};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// sent.record_sent(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX));
    /// // The player stopped feeding the instrument, and another one did.
    /// sent.forget_instrument();
    /// assert_eq!(sent, Checkpoint::for_unknown_instrument(config));
    /// ```
    pub fn forget_instrument(&mut self) {
        self.record.forget_instrument();
        self.record.output.begin();
    }

    /// Reads a MIDI 1.0 message the way the target's [`Receiver::translate`] does, and returns
    /// the MIDI 2.0 message to give [`record_sent`](Self::record_sent).
    ///
    /// The record of a MIDI 1.0 target takes each message you send it through this first, so
    /// that it has the parameter selection and the Data Entry the target has.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, control_change::ControllerNumber};
    /// # use tutti_midi_receiver::midi1::{channel_voice::Message, receiver as midi1};
    /// # use tutti_midi_receiver::{Checkpoint, Config};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let channel = MidiChannel::MIN;
    /// # let cc = |number, value| Message::control_change(
    /// #     ControllerNumber::new(number).unwrap(),
    /// #     U7::new(value).unwrap(),
    /// # );
    /// let mut told = Checkpoint::new(config);
    /// // RPN 00/00, the Pitch Bend Sensitivity, then its Data Entry.
    /// for message in [cc(101, 0), cc(100, 0), cc(6, 12), cc(38, 0)] {
    ///     if let Some(voice) = told.translate(channel, message) {
    ///         told.record_sent(channel, voice);
    ///     }
    /// }
    /// ```
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: channel_voice::Message,
    ) -> Option<ChannelVoice> {
        self.record.translate(channel, message)
    }

    /// Returns what the System Common messages had told ([`Receiver::system`]).
    #[must_use]
    pub fn system(&self) -> System {
        self.record.system
    }

    /// Creates the record of an instrument that may stand anywhere: one a player is connected to,
    /// which another song may have left at any value.
    ///
    /// A chase to it writes all the source was told, also at the value a receiver starts with. A
    /// [`reset`](Self::reset) keeps it so, and no such record equals one of [`new`](Self::new).
    /// Steps that no value came before are read from this receiver's own start, and the value
    /// they lead to is written.
    ///
    /// A message that put several values back, a Reset All Controllers or a Per-Note Management
    /// reset, is sent again, ahead of the values, where the source was told more of them than
    /// the record was sent ([`PutBacks`]). The record then has it, so a chase
    /// that follows sends none for it. What the source never was told, as a selected parameter,
    /// half a parameter number or a Data Entry LSB that waits, stays as the instrument has it,
    /// except where the chase has to write there for another reason: to write a parameter it
    /// selects its number.
    ///
    /// Keep one record for one source: a chase compares how often each of the two was put back,
    /// so take a new record for another source. A jump back to before such a message, to a
    /// place where the source counts no more of them than the record, does not undo what only
    /// the message can.
    ///
    /// A player that takes [`new`](Self::new) in its place gets no error and no count: its chase
    /// can leave out what was told at a start value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::{num::NonZeroUsize, ops::ControlFlow};
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver::{ChaseCursor, Checkpoint, Config, Receiver};
    /// use tutti_ump::{Group, midi2::{BendValue, ChannelVoice}};
    ///
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// // The song puts the Pitch Bend at its centre, where a receiver starts.
    /// let mut song = Receiver::<u32>::new(Group::MIN, config);
    /// let centre = ChannelVoice::PitchBend(BendValue::CENTER);
    /// song.receive(MidiChannel::MIN, centre, 0, |_| None);
    ///
    /// let count = |mut told: Checkpoint| {
    ///     let mut count = 0;
    ///     let _ = song.chase_paced(&mut told, &mut ChaseCursor::default(), |_| {
    ///         count += 1;
    ///         ControlFlow::Continue(())
    ///     });
    ///     count
    /// };
    /// assert_eq!(count(Checkpoint::new(config)), 0);
    /// assert_eq!(count(Checkpoint::for_unknown_instrument(config)), 1);
    /// ```
    #[must_use]
    pub fn for_unknown_instrument(config: Config) -> Self {
        let mut checkpoint = Self::new(config);
        checkpoint.record.is_start_unknown = true;
        checkpoint
    }

    /// Creates the checkpoint of a receiver that has been told nothing, with the room `config`
    /// asks for. It allocates.
    ///
    /// A chase to it takes the instrument to be at its start. For one that another song may have
    /// left anywhere, such as an instrument a player is connected to, use
    /// [`for_unknown_instrument`](Self::for_unknown_instrument). `new` there gives no error and no
    /// count: the chase can only leave out what the source was told at a start value, such as a
    /// Pitch Bend at its centre.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::{ChannelSettings, Checkpoint, Config, Receiver};
    /// # use tutti_midi_receiver::midi1::receiver as midi1;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let mut checkpoint = Checkpoint::new(config);
    /// receiver.checkpoint_into(&mut checkpoint)?;
    /// assert_eq!(checkpoint, receiver.checkpoint());
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    #[must_use]
    pub fn new(config: Config) -> Self {
        let channel_notes = midi1::Config {
            notes: NonZeroUsize::MIN,
            ..config.channel_notes
        };
        let mut record = Receiver::new(
            Group::MIN,
            Config {
                channel_notes,
                ..config
            },
        );
        record.output.per_note = PerNoteState::without_notes(
            config.start.per_note_pitch_bend_sensitivity(),
            config.per_note_values,
        );
        Self {
            record: Box::new(record),
        }
    }

    /// Takes a message you sent the target of this record, on `channel`: the record then has what
    /// the target has. Note messages change what a note starts with, and no note is kept. The
    /// record of a MIDI 1.0 target takes each message you send it through
    /// [`translate`](Self::translate) first.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_midi_receiver::{Checkpoint, Config, Receiver};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// receiver.receive(MidiChannel::MIN, bend, 1, |_| None);
    /// let mut sent = Checkpoint::new(config);
    /// sent.record_sent(MidiChannel::MIN, bend);
    /// assert_eq!(sent, receiver.checkpoint());
    /// ```
    pub fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        self.record.receive(channel, message, 0, |_| None);
    }

    /// Forgets what the target's `channel` was told
    /// ([`Receiver::forget_channel`]): for a channel that changed with no message to show it, as
    /// by hand at the instrument. The whole record is from then on one of an unknown start.
    /// Where anything may have changed, use [`forget_instrument`](Self::forget_instrument).
    ///
    /// # Examples
    ///
    /// The next chase writes the bend again:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use core::ops::ControlFlow;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{ChaseCursor, Checkpoint, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// source.receive(MidiChannel::MIN, bend, 1, |_| None);
    /// let mut sent = Checkpoint::new(config);
    /// sent.record_sent(MidiChannel::MIN, bend);
    /// sent.forget_channel(MidiChannel::MIN);
    /// let mut packets = 0;
    /// source.chase_paced(&mut sent, &mut ChaseCursor::default(), |_| {
    ///     packets += 1;
    ///     ControlFlow::Continue(())
    /// })?;
    /// assert_eq!(packets, 1);
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    pub fn forget_channel(&mut self, channel: MidiChannel) {
        self.record.forget_channel(channel);
    }

    /// Sets the Reset All Controllers lists of the target's `channel`, as
    /// [`Receiver::set_reset_lists`] does.
    ///
    /// # Examples
    ///
    /// See the example on [`record_sent`](Self::record_sent) for a record;
    /// [`Receiver::set_reset_lists`] for the lists.
    pub fn set_reset_lists(&mut self, channel: MidiChannel, lists: ResetLists) {
        self.record.set_reset_lists(channel, lists);
    }

    /// Says what the target's `channel` starts with, where that is not [`Config::start`], as
    /// [`Receiver::set_start`] does. Say it for a start you change on the receiver too:
    /// [`chase_to_start_paced`](Receiver::chase_to_start_paced) returns the target to what
    /// this record says it started with.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{Checkpoint, Config};
    /// # use tutti_units::Semitones;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let wide = ChannelSettings::DEFAULT.with_pitch_bend_sensitivity(Semitones::new(12.0));
    /// let mut sent = Checkpoint::new(config);
    /// sent.set_start(MidiChannel::MIN, &wide);
    /// let record = sent.into_record();
    /// assert_eq!(record.channel(MidiChannel::MIN).pitch_bend_sensitivity(), Semitones::new(12.0));
    /// ```
    pub fn set_start(&mut self, channel: MidiChannel, start: &ChannelSettings) {
        self.record.set_start(channel, start);
    }

    /// Returns the receiver the record is kept in: one that keeps no note. A layer that keeps
    /// more state than a [`Receiver`] has it as its own record's ([`ChaseRecord`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::receiver as midi1;
    /// # use tutti_midi_receiver::{Checkpoint, Config};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let record = Checkpoint::new(config).into_record();
    /// assert_eq!(record.config().channel_notes.notes.get(), 1);
    /// ```
    #[must_use]
    pub fn into_record(self) -> Box<Receiver<u8>> {
        self.record
    }

    /// Returns the values [`record_sent`](Self::record_sent) and a chase found no room for.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::receiver as midi1;
    /// # use tutti_midi_receiver::{Checkpoint, Config};
    /// # use tutti_units::Losses;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// assert_eq!(Checkpoint::new(config).losses(), Losses::ZERO);
    /// ```
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut losses = self.record.refused;
        losses += self.record.output.per_note.losses();
        losses
    }
}

/// A [`Checkpoint`] of a receiver with other room; nothing was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum CapacityMismatch {
    /// [`Config::parameters`] differs.
    #[error("the checkpoint holds parameters of another capacity than the receiver's")]
    Parameters {
        /// The capacity the checkpoint has.
        checkpoint: ParameterCapacity,
        /// The capacity of this receiver.
        receiver: ParameterCapacity,
    },
    /// [`Config::per_note_values`] differs.
    #[error("the checkpoint holds per-note values of another capacity than the receiver's")]
    PerNoteValues {
        /// The capacity the checkpoint has.
        checkpoint: PerNoteCapacity,
        /// The capacity of this receiver.
        receiver: PerNoteCapacity,
    },
    /// The room for notes of a [`ReportState`] differs.
    #[error("the report state has room for another number of notes than the receiver")]
    Notes {
        /// The room the state has.
        state: usize,
        /// The room of this receiver.
        receiver: usize,
    },
}

/// Where the MIDI 1.0 input of a Group's 16 channels stands.
///
/// A MIDI 1.0 setting takes several messages, and this is the part that has arrived: the RPN or
/// NRPN selected, a Data Entry half sent, the Bank Select, the velocity prefix and SoundFont's
/// NRPN selection. Read it with [`Receiver::parser_state`].
///
/// No message from [`Receiver::chase`] carries it. A fresh receiver that is to read the same
/// stream on from here needs both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParserState {
    translator: [TranslatorChannel; 16],
    soundfont: [Selector; 16],
}

/// Turns the messages of one Group into notes to start, change and stop.
///
/// `Id` is your own type for naming a note. See the [crate page](crate) for what each
/// message does.
///
/// # Examples
///
/// A key down, then up:
///
/// ```
/// # use core::num::NonZeroUsize;
/// # use tutti_ump::Group;
/// # use tutti_midi_receiver::ChannelSettings;
/// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
/// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
/// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
/// # use tutti_midi_receiver::{Config, Receiver};
/// # use tutti_units::{Cents, Semitones};
/// # let config = Config::new(
/// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
/// #     ChannelSettings::DEFAULT,
/// # );
/// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
/// # let channel = MidiChannel::MIN;
/// # let key = NoteNumber::new(60).unwrap();
/// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
/// let started = receiver.receive(channel, on, 1, |_| None);
/// assert_eq!(started, Some(1));
/// let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
/// let ended = receiver.receive(channel, off, 2, |_| None);
/// assert_eq!(ended, Some(1));
/// ```
#[derive(Debug)]
pub struct Receiver<Id> {
    group: Group,
    config: Config,
    notes: midi1::Receiver<Id, NoteData>,
    channels: [ChannelSettings; 16],
    /// What each channel starts with.
    starts: [ChannelSettings; 16],
    /// The channels given a start since a reset: every other has the configuration's, so
    /// nothing copies or compares it.
    own_starts: Set<MidiChannel>,
    /// The items each channel has been told since it last started.
    moved: [ItemSet; 16],
    /// The items a message gave a value since the start, also one a reset or a Mode message left
    /// where it was: what a chase to an unknown start writes.
    stated: [ItemSet; 16],
    /// How often the channels were put back, and by what.
    put_backs: PutBacks,
    /// The notes of each channel whose values a Per-Note Management message put back. A chase sends it again to a target that has had fewer.
    notes_reset: [Set<NoteNumber>; 16],
    /// The mode each channel powers up in.
    start_modes: [ModeSettings; 16],
    /// The Master Tuning, and the channels it moves.
    master_tuning: Semitones,
    master_tuned: Set<MidiChannel>,
    /// What a controller routed to Pitch Control adds to each channel's pitch.
    pitch_control: [Semitones; 16],
    /// The Pitch Control of each channel's Channel Pressure at full.
    pressure_at_full: [Semitones; 16],
    /// Where each channel's Control Change 74 is while it is routed.
    routed_timbre: [Option<RoutedTimbre>; 16],
    /// The RPN sequences and velocity prefixes of MIDI 1.0 input.
    translator: Translator,
    /// The SoundFont NRPN selection of each channel of MIDI 1.0 input.
    soundfont: [Selector; 16],
    reset_lists: [ResetLists; 16],
    parameters: ValuePool,
    /// Of a record: the target stands anywhere, so what it was not told it may not have.
    is_start_unknown: bool,
    /// The parameters there was no room for.
    refused: Losses,
    /// What the System Common messages told.
    system: System,
    output: Output<Id>,
}

impl<Id: Copy + Eq + core::hash::Hash> Clone for Receiver<Id> {
    /// A copy with the original's room: a derived clone would shrink it, and a message would
    /// then allocate.
    fn clone(&self) -> Self {
        let mut out = Vec::with_capacity(self.output.out.capacity());
        out.extend_from_slice(&self.output.out);
        Self {
            group: self.group,
            config: self.config,
            notes: self.notes.clone(),
            channels: self.channels,
            starts: self.starts,
            own_starts: self.own_starts,
            moved: self.moved,
            stated: self.stated,
            put_backs: self.put_backs,
            notes_reset: self.notes_reset,
            start_modes: self.start_modes,
            master_tuning: self.master_tuning,
            master_tuned: self.master_tuned,
            pitch_control: self.pitch_control,
            pressure_at_full: self.pressure_at_full,
            routed_timbre: self.routed_timbre,
            translator: self.translator.clone(),
            soundfont: self.soundfont,
            reset_lists: self.reset_lists,
            parameters: self.parameters.clone(),
            is_start_unknown: self.is_start_unknown,
            refused: self.refused,
            system: self.system,
            output: Output {
                per_note: self.output.per_note.clone(),
                out,
                given: self.output.given,
                changes: self.output.changes,
            },
        }
    }
}

impl Receiver<u8> {
    /// Has a [record](ChaseRecord) read MIDI 1.0 as `group`'s from now, with what it has read
    /// so far: a chase writes on one Group, which may be another than the source's.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::receiver as midi1;
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut record = Receiver::<u8>::new(Group::MIN, config);
    /// record.set_group(Group::MAX);
    /// assert_eq!(record.group(), Group::MAX);
    /// ```
    pub fn set_group(&mut self, group: Group) {
        if self.group == group {
            return;
        }
        let read = self.parser_state();
        self.group = group;
        self.restore_parser_state(&read);
    }
}

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
    /// Creates a receiver for the channels of `group`.
    ///
    /// This is the only call that allocates. See the [type's example](Self#examples).
    #[must_use]
    pub fn new(group: Group, config: Config) -> Self {
        let notes = midi1::Receiver::new(config.channel_notes);
        let mut start_modes = [notes.mode_settings(MidiChannel::MIN); 16];
        for (mode, channel) in start_modes.iter_mut().zip(MidiChannel::all()) {
            *mode = notes.mode_settings(channel);
        }
        Self {
            group,
            config,
            notes,
            channels: config.starts(),
            starts: config.starts(),
            own_starts: Set::EMPTY,
            moved: [ItemSet::EMPTY; 16],
            stated: [ItemSet::EMPTY; 16],
            put_backs: PutBacks::default(),
            notes_reset: [Set::EMPTY; 16],
            start_modes,
            master_tuning: Semitones::new(0.0),
            master_tuned: Set::from_iter(MidiChannel::all()),
            pitch_control: [Semitones::new(0.0); 16],
            pressure_at_full: [Semitones::new(0.0); 16],
            routed_timbre: [None; 16],
            translator: Translator::new().with_msb_at_once(),
            soundfont: [Selector::NONE; 16],
            reset_lists: [ResetLists::NONE; 16],
            parameters: ValuePool::new(Parameter::OWNERS, config.parameters.get()),
            is_start_unknown: false,
            refused: Losses::ZERO,
            system: System::default(),
            output: Output {
                // A note that sounds, and one that fades, may each follow per-note messages
                // and keep values.
                per_note: PerNoteState::with_notes(
                    GroupsSpanned::MIN,
                    config.start.per_note_pitch_bend_sensitivity(),
                    config.per_note_values,
                    config
                        .channel_notes
                        .notes
                        .saturating_add(config.channel_notes.notes.get()),
                )
                .with_kept_room(2 * config.channel_notes.notes.get()),
                out: Vec::with_capacity(config.max_events()),
                given: 0,
                changes: Changes::default(),
            },
        }
    }

    /// Whether this is the record of an instrument that may stand anywhere, as
    /// [`Checkpoint::for_unknown_instrument`] makes it: a layer above, which reads the record as
    /// a receiver, chases its own state by the same rule. A [`Receiver`] is one once
    /// [`forget_channel`](Self::forget_channel) or
    /// [`forget_instrument`](Self::forget_instrument) was called on it, and stays one over
    /// [`reset`](Self::reset).
    #[must_use]
    pub const fn has_unknown_start(&self) -> bool {
        self.is_start_unknown
    }

    /// Whether a message told `channel` its program, program 0 too. A channel that was told
    /// none plays the program it starts with here, which an instrument with an unknown start
    /// may not.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver::{Config, Receiver};
    /// use tutti_ump::{Group, midi2::ChannelVoice};
    ///
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert!(!receiver.was_told_program(MidiChannel::MIN));
    /// let first = ChannelVoice::ProgramChange { program: U7::MIN, bank: None };
    /// receiver.receive(MidiChannel::MIN, first, 0, |_| None);
    /// assert!(receiver.was_told_program(MidiChannel::MIN));
    /// ```
    #[must_use]
    pub fn was_told_program(&self, channel: MidiChannel) -> bool {
        self.stated[channel.index()].contains(ChannelItem::Value(ChannelValue::Program))
    }

    /// Returns the configuration it was built with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
    }

    /// Records that `channel` was sent `value` under `controller`, for a layer that gives one
    /// channel's message to others. It is what
    /// [`ChannelSettings::last_received`] then reads, for a number that
    /// [`translate`](Self::translate) takes up into another message or that keeps no value here
    /// (see [`ChannelSettings`]): a layer has no other way to give one. Nothing else changes,
    /// and any other number is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// use tutti_ump::Group;
    ///
    /// let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let entry = ControllerNumber::DATA_ENTRY_MSB;
    /// receiver.set_last_received(MidiChannel::MIN, entry, U7::new(12).unwrap());
    /// let told = receiver.items(MidiChannel::MIN).settings.last_received(entry);
    /// assert_eq!(told.map(|value| value.to_u7().get()), Some(12));
    /// ```
    pub fn set_last_received(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: U7,
    ) {
        if read_back_by_number(controller) {
            self.channels[channel.index()].set_controller_midi1(controller, value);
        }
    }

    /// Converts a MIDI 1.0 message to MIDI 2.0, ready for [`receive`](Self::receive).
    ///
    /// It follows the Default Translation (M2-104 Appendix D.3): a Note On at velocity 0 is a Note
    /// Off, and a Control Change 88 adds finer detail to the next velocity. It returns `None` for a
    /// message that is only part of a sequence.
    ///
    /// A registered parameter is complete at its Data Entry MSB, and again at its LSB. A Data
    /// Increment or Decrement (RP-018) of one the channel keeps comes back as the value it makes.
    ///
    /// An NRPN of bank 120 is read as SoundFont 2.04 section 9.6 has it ([`soundfont_nrpn`]), not
    /// as the Default Translation does: the Assignable Controller comes at the Data Entry MSB
    /// alone, with the LSB sent before it.
    ///
    /// # Examples
    ///
    /// A MIDI 1.0 Note On at velocity 0 is a Note Off:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// use tutti_midi_receiver::midi1::channel_voice::Message;
    ///
    /// let silent = Message::NoteOn { note: key, velocity: U7::MIN };
    /// assert!(matches!(
    ///     receiver.translate(channel, silent),
    ///     Some(ChannelVoice::NoteOff { .. })
    /// ));
    /// ```
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: channel_voice::Message,
    ) -> Option<ChannelVoice> {
        let address = Address {
            group: self.group,
            channel,
        };
        if let channel_voice::Message::ControlChange { controller, value } = message
            && read_back_by_number(controller)
            && let Some(read) = self.notes.voice_channel(channel)
        {
            self.channels[read.index()].set_controller_midi1(controller, value);
        }
        let read = self.notes.voice_channel(channel);
        if let channel_voice::Message::ControlChange { controller, .. } = message
            && read.is_some()
        {
            self.output.changes.controllers.insert(controller);
            self.output.changes.channels.extend(read);
        }
        let mut selects = false;
        let mut generator = None;
        if let channel_voice::Message::ControlChange { controller, value } = message {
            generator = self.soundfont[channel.index()]
                .receive_control_change(controller, value)
                .map(|(index, data)| ChannelVoice::AssignableController {
                    controller: Nrpn::new(soundfont_nrpn::BANK, index),
                    value: ControlValue::from(data),
                });
            selects = SELECTS.contains(&controller);
            if let Some(step) = DataStep::from_controller(controller)
                && let Some(read) = read
                && let Some(voice) = self.step_selected(address, read, step)
            {
                return Some(voice);
            }
        }
        let packet = Ump::from(Message::Midi1ChannelVoice(address, message));
        let packet = self.translator.push(packet).packet();
        let translated = packet.and_then(|packet| match packet.decode() {
            Ok(Message::Midi2ChannelVoice(_, voice)) => Some(voice),
            _ => None,
        });
        if selects && let Some(read) = read {
            self.set_translator_data_msb(address, read, translated);
        }
        // SoundFont's Data Entry is read by its own rule, not by the Default Translation's.
        generator
            .or(translated.filter(|voice| {
                !matches!(voice, ChannelVoice::AssignableController { controller, .. }
                    if controller.bank() == soundfont_nrpn::BANK)
            }))
            .filter(|voice| {
                self.config.reads_nrpn
                    || !matches!(voice, ChannelVoice::AssignableController { .. })
            })
    }

    /// The setting a Data Increment or Decrement of the parameter `address` has selected makes
    /// of the value `read` has (RP-018). A parameter with no value yet steps from 0.
    fn step_selected(
        &self,
        address: Address,
        read: MidiChannel,
        step: DataStep,
    ) -> Option<ChannelVoice> {
        let now = |parameter| {
            self.parameter(read, parameter)
                .map_or(DataEntry::from(ControlValue::MIN), DataEntry::from)
        };
        if let Some(rpn) = self.translator.selected_registered(address) {
            let value = match Parameter::try_from(rpn).ok() {
                Some(parameter) => ControlValue::from_registered(
                    rpn.index(),
                    step.apply(rpn, now(parameter)).to_u14(),
                ),
                None => ControlValue::from(self.channels[read.index()].step_data(rpn, step)?),
            };
            return Some(ChannelVoice::RegisteredController {
                controller: rpn,
                value,
            });
        }
        let nrpn = self.translator.selected_assignable(address)?;
        let parameter = Parameter::try_from(nrpn)
            .ok()
            .filter(|_| self.config.reads_nrpn)?;
        // No registered number's own step: one of the 14 bits.
        let data = step.apply(Rpn::NULL, now(parameter));
        Some(ChannelVoice::AssignableController {
            controller: nrpn,
            value: ControlValue::from(data.to_u14()),
        })
    }

    /// A select has named a parameter: gives the Translator the MSB of the value `read` has of
    /// it, so that a lone LSB fine-tunes that parameter and not the one before. `sent` is what
    /// the select made the Translator send, which `read` has not been told yet.
    fn set_translator_data_msb(
        &mut self,
        address: Address,
        read: MidiChannel,
        sent: Option<ChannelVoice>,
    ) {
        let settings = &self.channels[read.index()];
        let data = if let Some(rpn) = self.translator.selected_registered(address) {
            if matches!(sent, Some(ChannelVoice::RegisteredController { controller, .. })
                if controller == rpn)
            {
                return;
            }
            match Parameter::try_from(rpn).ok() {
                Some(parameter) => self.parameter(read, parameter).map(DataEntry::from),
                None => settings.registered_data(rpn),
            }
        } else if let Some(nrpn) = self.translator.selected_assignable(address) {
            if matches!(sent, Some(ChannelVoice::AssignableController { controller, .. })
                if controller == nrpn)
            {
                return;
            }
            Parameter::try_from(nrpn)
                .ok()
                .and_then(|parameter| self.parameter(read, parameter))
                .map(DataEntry::from)
        } else {
            None
        };
        if let Some(data) = data {
            self.translator.set_data_msb(address, data.msb());
        }
    }

    /// Returns what a 3D Sound Controller is on `channel`: the value a message gave it, or the
    /// default, which it has at power-up and after Reset All Controllers.
    ///
    /// It works relative to what the channel's other controls and the preset set, Pan for one,
    /// and replaces none of them (RP-049 p.2), so your instrument adds it to those.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::Group;
    /// use tutti_midi_receiver::midi1::parameter_number::three_dimensional_sound::{Parameter, Value};
    /// use tutti_units::Azimuth;
    ///
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let azimuth = receiver.three_dimensional_sound(MidiChannel::MIN, Parameter::Azimuth);
    /// assert_eq!(azimuth, Value::Azimuth(Azimuth::new(0.0)));
    /// ```
    #[must_use]
    pub fn three_dimensional_sound(
        &self,
        channel: MidiChannel,
        parameter: three_dimensional_sound::Parameter,
    ) -> three_dimensional_sound::Value {
        Parameter::registered(parameter.rpn())
            .and_then(|kept| self.parameter(channel, kept))
            .map_or_else(
                || parameter.default_value(),
                |value| {
                    let data = DataEntry::from(value);
                    three_dimensional_sound::Value::from_data_entry(parameter, data)
                },
            )
    }

    /// Returns the value `channel` has of `parameter`, or `None` if it has been told none.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Item, Parameter, Receiver};
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// use tutti_midi_receiver::midi1::parameter_number::Nrpn;
    ///
    /// let number = Nrpn::new(U7::new(3).unwrap(), U7::new(4).unwrap());
    /// let parameter = Parameter::try_from(number).unwrap();
    /// assert_eq!(receiver.parameter(channel, parameter), None);
    ///
    /// let message = ChannelVoice::AssignableController {
    ///     controller: number,
    ///     value: ControlValue::CENTER,
    /// };
    /// receiver.receive(channel, message, 1, |_| None);
    /// assert!(receiver.take_changes().parameters.contains(channel));
    /// assert_eq!(receiver.parameter(channel, parameter), Some(ControlValue::CENTER));
    /// assert_eq!(receiver.parameters(channel).count(), 1);
    /// ```
    #[must_use]
    pub fn parameter(&self, channel: MidiChannel, parameter: Parameter) -> Option<ControlValue> {
        let (owner, id) = parameter.place(channel.index());
        self.parameters.get(owner, id)
    }

    /// Returns what Note Number `note` of `channel` was told of `which`, or `None`.
    ///
    /// It is the value the next note of the number starts with, and what a sounding one has of
    /// its [Poly Pressure](PerNote::Pressure) or of a controller.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # use tutti_midi_receiver::{Config, PerNote, Receiver};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let note = NoteNumber::new(60).unwrap();
    /// let value = ControlValue::CENTER;
    /// receiver.receive(channel, ChannelVoice::PolyPressure { note, value }, 1, |_| None);
    /// assert_eq!(receiver.per_note(channel, note, PerNote::Pressure), Some(value));
    /// assert_eq!(receiver.per_note_values(channel, note).count(), 1);
    /// ```
    #[must_use]
    pub fn per_note(
        &self,
        channel: MidiChannel,
        note: NoteNumber,
        which: PerNote,
    ) -> Option<ControlValue> {
        self.output
            .per_note
            .value(Address::from(channel), note, which)
    }

    /// Returns everything Note Number `note` of `channel` was told, in the order of [`PerNote`].
    ///
    /// See the example on [`per_note`](Self::per_note).
    pub fn per_note_values(
        &self,
        channel: MidiChannel,
        note: NoteNumber,
    ) -> impl Iterator<Item = (PerNote, ControlValue)> + '_ {
        self.output.per_note.values(Address::from(channel), note)
    }

    /// Has Reset All Controllers on `channel` follow `lists`, the lists of the Profiles that
    /// are on there, in place of any given before.
    ///
    /// They stay until set again: [`reset`](Self::reset),
    /// [`reset_channel`](Self::reset_channel) and [`restore`](Self::restore) leave them.
    /// [`reset_controllers`](Self::reset_controllers) follows them as for a value of 0.
    ///
    /// # Examples
    ///
    /// A Profile that keeps Modulation:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// use tutti_midi_receiver::{Reset, ResetList, ResetLists, ResetValues, Unlisted};
    ///
    /// static LIST: ResetList = ResetList {
    ///     controllers: &[(ControllerNumber::MODULATION_WHEEL, Reset::Keep)],
    ///     parameters: &[],
    ///     settings: &[],
    ///     unlisted: Unlisted::Rp015,
    ///     values: ResetValues::Any,
    /// };
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// let mut lists = ResetLists::NONE;
    /// assert_eq!(lists.push(&LIST), Ok(()));
    /// receiver.set_reset_lists(channel, lists);
    /// let modulation = ControllerNumber::MODULATION_WHEEL;
    /// let full = ChannelVoice::control_change(modulation, ControlValue::MAX);
    /// receiver.receive(channel, full, 1, |_| None);
    /// receiver.reset_controllers(channel);
    /// assert_eq!(receiver.channel(channel).controller(modulation), ControlValue::MAX);
    /// ```
    pub fn set_reset_lists(&mut self, channel: MidiChannel, lists: ResetLists) {
        self.reset_lists[channel.index()] = lists;
    }

    /// Returns the lists Reset All Controllers follows on `channel`.
    #[must_use]
    pub fn reset_lists(&self, channel: MidiChannel) -> ResetLists {
        self.reset_lists[channel.index()]
    }

    /// Returns every parameter `channel` has been told, the registered ones first, each kind in
    /// the order of its numbers.
    ///
    /// See the example on [`parameter`](Self::parameter).
    pub fn parameters(
        &self,
        channel: MidiChannel,
    ) -> impl Iterator<Item = (Parameter, ControlValue)> + '_ {
        Parameter::owners(channel.index())
            .into_iter()
            .flat_map(|owner| {
                self.parameters
                    .iter(owner)
                    .filter_map(move |(id, value)| Some((Parameter::from_place(owner, id)?, value)))
            })
    }

    /// Returns the next thing to do, or `None` when the list is done.
    ///
    /// [`receive`](Self::receive) and every other call that reports events starts a new list:
    /// [`retune`](Self::retune), [`return_item`](Self::return_item),
    /// [`recapture`](Self::recapture), the tuning and channel calls,
    /// [`turn_voices_off`](Self::turn_voices_off), [`restore`](Self::restore) and
    /// [`reset`](Self::reset). Events not taken before it are gone, which can leave a voice
    /// sounding, so take them all after each such call. [`release`](Self::release),
    /// [`stop`](Self::stop), [`stop_fading`](Self::stop_fading), [`end`](Self::end) and every
    /// read leave the list as it is, so you may call them while you take it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive(channel, on, 1, |_| None);
    /// while let Some(event) = receiver.next_event() {
    ///     if let Event::Note(midi1::Event::Start(note)) = event {
    ///         // Start a voice; here there is none to be had.
    ///         receiver.stop(note.id);
    ///     }
    /// }
    /// assert_eq!(receiver.pitch(1), None);
    /// ```
    #[must_use = "an event not taken is lost at the next list"]
    pub fn next_event(&mut self) -> Option<Event<Id>> {
        let event = self.output.out.get(self.output.given).copied()?;
        self.output.given += 1;
        Some(event)
    }

    /// Returns what changed since the last call of this, and starts again from nothing.
    ///
    /// One message fills the events and the changes together: take the events first.
    ///
    /// In it is what a message gave or changed, one [`receive`](Self::receive),
    /// [`receive_note_on`](Self::receive_note_on) or
    /// [`receive_note_off`](Self::receive_note_off) read and one
    /// [`translate`](Self::translate) kept, a Reset All Controllers among them, and what
    /// [`turn_voices_off`](Self::turn_voices_off),
    /// [`reset_controllers`](Self::reset_controllers) and
    /// [`set_pitch_bend_sensitivity`](Self::set_pitch_bend_sensitivity) change. Not in it is
    /// what your other calls did: after [`restore`](Self::restore), [`reset`](Self::reset),
    /// [`reset_channel`](Self::reset_channel), [`clear_channel`](Self::clear_channel) or
    /// [`return_item`](Self::return_item), read again what you keep.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let volume = ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, ControlValue::MAX);
    /// receiver.receive(MidiChannel::MIN, volume, 1, |_| None);
    /// let changes = receiver.take_changes();
    /// assert!(changes.controllers.contains(ControllerNumber::CHANNEL_VOLUME));
    /// assert!(receiver.take_changes().controllers.is_empty());
    /// ```
    pub fn take_changes(&mut self) -> Changes {
        core::mem::take(&mut self.output.changes)
    }

    /// Reads one message of `channel`, naming a note it starts `id`.
    ///
    /// On a Mono channel (one note at a time) with other keys still down, a Note Off asks `choose`
    /// which key sounds next, as in
    /// [`midi1::receiver::Receiver::note_off`](tutti_midi1::receiver::Receiver::note_off).
    /// Keys are in equal temperament; for another tuning use
    /// [`receive_tuned`](Self::receive_tuned).
    ///
    /// Returns the id of the note the message is about: `id` for a Note On that was taken,
    /// whether or not it sounds yet, the note a Note Off ended, and `None` for every other
    /// message. Where a Note Off of a Mono channel gives the sound to a key still down, it
    /// returns the note that ended, and that key's note comes as a
    /// [`Retarget`](midi1::Event::Retarget), [`Retrigger`](midi1::Event::Retrigger) or
    /// [`Start`](midi1::Event::Start).
    ///
    /// See the [type's example](Self#examples).
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        self.receive_tuned(channel, message, id, |_, _| Semitones::new(0.0), choose)
    }

    /// Starts the note of `key` on `channel`, naming it `id`.
    ///
    /// It does what [`receive`](Self::receive) does with a Note On, for a caller who has the
    /// note's parts and no message.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::Velocity;
    /// use tutti_midi_receiver::NoteData;
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_ump::midi2::Attribute;
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// let data = NoteData {
    ///     velocity: Velocity::new(0x8000),
    ///     attribute: Attribute::NoAttributeData,
    /// };
    /// assert_eq!(receiver.receive_note_on(channel, key, data, 1), Some(1));
    /// ```
    pub fn receive_note_on(
        &mut self,
        channel: MidiChannel,
        key: NoteNumber,
        data: NoteData,
        id: Id,
    ) -> Option<Id> {
        let message = ChannelVoice::NoteOn {
            note: key,
            velocity: data.velocity,
            attribute: data.attribute,
        };
        self.receive(channel, message, id, |_| None)
    }

    /// Ends the note of `key` on `channel`.
    ///
    /// It does what [`receive`](Self::receive) does with a Note Off. It returns the
    /// note that ended. `choose` says which key sounds next on a Mono channel.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::Velocity;
    /// use tutti_midi_receiver::NoteData;
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_ump::midi2::Attribute;
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// let data = NoteData {
    ///     velocity: Velocity::new(0x8000),
    ///     attribute: Attribute::NoAttributeData,
    /// };
    /// assert_eq!(receiver.receive_note_on(channel, key, data, 1), Some(1));
    /// assert_eq!(receiver.receive_note_off(channel, key, data, |_| None), Some(1));
    /// ```
    pub fn receive_note_off(
        &mut self,
        channel: MidiChannel,
        key: NoteNumber,
        data: NoteData,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        self.output.begin();
        self.notes.voice_channel(channel).and_then(|read| {
            self.output.changes.channels.insert(read);
            let tuning = |_, _| Semitones::new(0.0);
            let before = self.notes.mode_settings(read);
            let note = self.end_note(channel, read, key, data, &tuning, choose);
            self.mark_mode_moved(read, before);
            note
        })
    }

    /// Like [`receive`](Self::receive), for keys tuned away from equal temperament.
    ///
    /// `tuning` says how far `key` of `channel` sounds from equal temperament. It is asked when a
    /// note starts.
    ///
    /// While the instrument [is fallen back](midi1::Receiver::is_fallen_back) from Mode 4,
    /// Pitch Bend, Channel Pressure and every
    /// [continuous controller](ControllerNumber::is_continuous) are ignored (p. 23).
    ///
    /// # Examples
    ///
    /// Every key a quarter tone sharp:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive_tuned(channel, on, 1, |_, _| Semitones::new(0.5), |_| None);
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(60.5)));
    /// ```
    pub fn receive_tuned(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        tuning: impl Fn(MidiChannel, NoteNumber) -> Semitones,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        self.output.begin();
        // A receiver fallen back from Mode 4 ignores what one voice's part moves (p. 23).
        let continuous = match message {
            ChannelVoice::PitchBend(_) | ChannelVoice::ChannelPressure(_) => true,
            ChannelVoice::ControlChange { controller, .. } => controller.is_continuous(),
            _ => false,
        };
        if continuous && self.notes.is_fallen_back(channel) {
            return None;
        }
        let voice_channel = self.notes.voice_channel(channel);
        let read = voice_channel.unwrap_or(channel);
        if voice_channel.is_some() || self.is_basic(channel) {
            self.output.changes.channels.insert(read);
        }
        let before = self.notes.mode_settings(read);
        // The channel whose values the message is for.
        let mut moved = read;
        let note = match voice_channel {
            // The channel note receiver says where a Mode message is read (pp. 20, 24).
            _ if matches!(message, ChannelVoice::ControlChange { controller, .. }
                if controller.is_channel_mode()) =>
            {
                if let ChannelVoice::ControlChange { controller, value } = message
                    && let Some(on) = self.notes.control_channel(channel, controller)
                {
                    moved = on;
                    self.receive_mode_message(on, controller, value, &tuning);
                }
                None
            }
            Some(read) => self.receive_voice(channel, read, message, id, &tuning, choose),
            None => None,
        };
        self.mark_mode_moved(read, before);
        self.follow_channel(moved);
        note
    }

    /// Returns `item` of `channel` to the value it has in the channel's [start](Self::start), and
    /// forgets that it was told.
    ///
    /// A pedal or switch is released too. [`items`](Self::items) then gives the message that
    /// sends the value on.
    ///
    /// # Examples
    ///
    /// The volume returns to where the channel started:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # use tutti_units::Semitones;
    /// use tutti_midi_receiver::{ChannelItem, ChannelSettings, DataController};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// let item = ChannelItem::Controller(DataController::new(volume).ok_or("no value")?);
    /// let down = ChannelVoice::control_change(volume, ControlValue::MIN);
    /// receiver.receive(channel, down, 1, |_| None);
    /// let start = *receiver.start(channel);
    /// receiver.return_item(channel, item, |_, _| Semitones::new(0.0));
    /// assert_eq!(receiver.channel(channel).volume(), start.volume());
    /// assert!(!receiver.moved(channel).contains(item));
    /// # Ok::<(), &str>(())
    /// ```
    pub fn return_item(
        &mut self,
        channel: MidiChannel,
        item: impl Into<Item>,
        tuning: impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        let start = self.starts[channel.index()];
        self.return_item_to(channel, item, &start, tuning);
    }

    /// Puts the pedal or switch `controller` (Control Changes 64 to 69) of `channel` where the
    /// channel's [start](Self::start) has it, in the note rules alone: the value the channel was
    /// told stays. This is for a mode that gives the controller other work, from where it moves
    /// no note (General MIDI 2 section 4.6.2). Another controller number does nothing, and
    /// neither does a receiver that [keeps](midi1::PedalsAndModes::Keep) its pedals.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # use tutti_units::Semitones;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// let damper = ControllerNumber::DAMPER_PEDAL;
    /// let down = ChannelVoice::control_change(damper, ControlValue::MAX);
    /// receiver.receive(channel, down, 1, |_| None);
    /// receiver.return_pedal(channel, damper, |_, _| Semitones::new(0.0));
    /// assert!(!receiver.channel_notes().is_damper_down(channel));
    /// assert_eq!(receiver.channel(channel).controller(damper), ControlValue::MAX);
    /// ```
    pub fn return_pedal(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        tuning: impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        self.output.begin();
        if let Some(read) = self.notes.voice_channel(channel)
            && SWITCH_CONTROLLERS.contains(&controller)
        {
            let to = self.starts[read.index()].controller(controller).to_u7();
            self.follow_pedal(read, controller, to, &tuning);
            self.follow_channel(read);
        }
    }

    /// [`return_item`](Self::return_item) with the value `item` has in `values` in place of the
    /// start's, for a mode that has power-up values of its own and keeps the channel's start.
    pub fn return_item_to(
        &mut self,
        channel: MidiChannel,
        item: impl Into<Item>,
        values: &ChannelSettings,
        tuning: impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        self.output.begin();
        self.return_item_value(channel, item.into(), values, &tuning);
        if let Some(read) = self.notes.voice_channel(channel) {
            self.follow_channel(read);
        }
    }

    fn return_item_value(
        &mut self,
        channel: MidiChannel,
        item: Item,
        values: &ChannelSettings,
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        let Some(read) = self.notes.voice_channel(channel) else {
            return;
        };
        let index = read.index();
        let start = *values;
        let item = match item {
            Item::Channel(item) => item,
            // A parameter starts with no value.
            Item::Parameter(parameter) => {
                let (owner, id) = parameter.place(index);
                self.parameters.remove(owner, id);
                return;
            }
        };
        match item {
            ChannelItem::Value(
                ChannelValue::Omni | ChannelValue::Mono | ChannelValue::PortamentoSource,
            ) => {
                let mut mode = Channel {
                    settings: self.channels[index],
                    mode: self.notes.mode_settings(read),
                };
                let from = Channel {
                    settings: start,
                    mode: self.start_modes[index],
                };
                mode.copy_item(&from, item);
                self.apply_notes(read, tuning, |notes| {
                    (None, notes.set_mode_settings(read, mode.mode))
                });
            }
            ChannelItem::Controller(controller) => {
                // Every pedal and switch starts off.
                self.apply_notes(read, tuning, |notes| {
                    (
                        None,
                        notes.control_change(channel, controller.get(), U7::MIN),
                    )
                });
                self.channels[index].copy_item(&start, item);
            }
            ChannelItem::Value(channel_value) => {
                let pitch = self.channel_parts(read);
                self.channels[index].copy_item(&start, item);
                if channel_value == ChannelValue::PerNotePitchBendSensitivity {
                    self.send_per_note_sensitivity(read);
                }
                self.report_if_moved(read, pitch);
            }
            ChannelItem::Generator(_) => self.channels[index].copy_item(&start, item),
        }
        self.moved[index].remove(item);
        self.stated[index].remove(item);
    }

    /// Returns the items `channel` has been told since it last started, by any message.
    ///
    /// An item told its starting value again is one of them.
    ///
    /// See the example on [`return_item`](Self::return_item).
    #[must_use]
    pub fn moved(&self, channel: MidiChannel) -> ItemSet {
        self.moved[channel.index()]
    }

    /// Returns `channel`'s settings and mode, to compare, copy and send by [`ChannelItem`].
    ///
    /// # Examples
    ///
    /// The message that sets Pitch Bend where `channel` has it:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_ump::Group;
    /// use tutti_midi_receiver::{ChannelItem, ChannelValue};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let channel = receiver.items(MidiChannel::MIN);
    /// assert!(channel.message(ChannelItem::Value(ChannelValue::PitchBend)).is_some());
    /// ```
    #[must_use]
    pub fn items(&self, channel: MidiChannel) -> Channel {
        Channel {
            settings: self.channels[channel.index()],
            mode: self.notes.mode_settings(channel),
        }
    }

    /// Moves the tuning of the key that note `id` sounds to `tuning` from equal temperament.
    ///
    /// A bent note is told its new pitch. [`pitch`](Self::pitch) reports it for any note.
    ///
    /// # Examples
    ///
    /// Retuning a sounding key a quarter tone up:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(channel, on, 1, |_| None);
    /// receiver.retune(1, Semitones::new(0.5));
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(60.5)));
    /// ```
    pub fn retune(&mut self, id: Id, tuning: Semitones) {
        self.output.begin();
        let Some((address, number)) = self.locate(id) else {
            return;
        };
        let before = self.note_pitch(id).map(|pitch| pitch.key);
        // The per-note state's own event says the pitch in its parts; a moved key is `Retune`.
        self.output.per_note.retune(address, number, id, tuning);
        if let Some(pitch) = self.note_pitch(id)
            && before != Some(pitch.key)
        {
            self.output.out.push(Event::Retune { id, key: pitch.key });
        }
    }

    /// Sets the device-wide tuning, as an offset from A440, for the notes of `channels`.
    ///
    /// The offset is CA-025's sum of Master Fine and Coarse Tuning. Leave out the channel of a
    /// key-based instrument such as drums, whose keys are not pitches: CA-025 asks that the message
    /// not shift notes there. Its events are an [`Event::ChannelPitch`] for each channel of `channels`,
    /// and for each one that a tuning no longer moves.
    ///
    /// # Examples
    ///
    /// A semitone up on every channel:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive(channel, on, 1, |_| None);
    /// receiver.set_master_tuning(Semitones::new(1.0), MidiChannel::all().collect());
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(61.0)));
    /// assert_eq!(receiver.master_tuning(channel), Semitones::new(1.0));
    /// ```
    pub fn set_master_tuning(&mut self, tuning: Semitones, channels: Set<MidiChannel>) {
        self.output.begin();
        let mut before = [(Semitones::new(0.0), Semitones::new(0.0)); 16];
        for channel in MidiChannel::all() {
            before[channel.index()] = self.channel_parts(channel);
        }
        self.master_tuning = tuning;
        self.master_tuned = channels;
        for channel in MidiChannel::all() {
            self.report_if_moved(channel, before[channel.index()]);
        }
    }

    /// Adds `pitch` to the notes of `channel`, for a controller you have assigned to pitch.
    ///
    /// This is CA-022's Controller Destination Setting. Which controller it is and how far it
    /// reaches are yours to decide, and you pass the total here. It becomes part of the
    /// [`channel_pitch`](Self::channel_pitch). Returns the [`Event::ChannelPitch`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive(channel, on, 1, |_| None);
    /// receiver.set_pitch_control(channel, Semitones::new(-1.0));
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(59.0)));
    /// assert_eq!(receiver.pitch_control(channel), Semitones::new(-1.0));
    /// ```
    pub fn set_pitch_control(&mut self, channel: MidiChannel, pitch: Semitones) {
        self.output.begin();
        let before = self.channel_parts(channel);
        self.pitch_control[channel.index()] = pitch;
        self.report_if_moved(channel, before);
    }

    /// Returns what [`set_pitch_control`](Self::set_pitch_control) last gave `channel`, 0 until
    /// then.
    ///
    /// See the example on [`set_pitch_control`](Self::set_pitch_control).
    #[must_use]
    pub fn pitch_control(&self, channel: MidiChannel) -> Semitones {
        self.pitch_control[channel.index()]
    }

    /// Sets the Pitch Control of a note of `channel` at full Poly Pressure, the destination
    /// CA-022 gives Polyphonic Key Pressure: 0 at first. Which the range is, is yours, as for
    /// [`set_pitch_control`](Self::set_pitch_control).
    ///
    /// Each note has its share of it, by its own pressure, in its
    /// [`per_note_bend`](NotePitch::per_note_bend), with its Per-Note Pitch Bend. Gives the
    /// pitch of each sounding note this moves.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue, Velocity};
    /// # use tutti_units::Semitones;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// let note = NoteNumber::new(60).unwrap();
    /// receiver.set_poly_key_pressure_pitch_control(channel, Semitones::new(2.0));
    /// receiver.receive(channel, ChannelVoice::note_on(note, Velocity::new(0x8000)), 1, |_| None);
    /// let pressure = ChannelVoice::PolyPressure { note, value: ControlValue::MAX };
    /// receiver.receive(channel, pressure, 2, |_| None);
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(62.0)));
    /// ```
    pub fn set_poly_key_pressure_pitch_control(
        &mut self,
        channel: MidiChannel,
        at_full: Semitones,
    ) {
        self.output.begin();
        self.output.push_per_note(|state| {
            state.set_poly_key_pressure_pitch_control(Address::from(channel), at_full)
        });
    }

    /// Returns what
    /// [`set_poly_key_pressure_pitch_control`](Self::set_poly_key_pressure_pitch_control) last
    /// gave `channel`, 0 until then.
    #[must_use]
    pub fn poly_key_pressure_pitch_control(&self, channel: MidiChannel) -> Semitones {
        self.output
            .per_note
            .poly_key_pressure_pitch_control(Address::from(channel))
    }

    /// Gives `channel` its Manager Channel, as in an MPE zone (M1-100), or takes it away. A
    /// Manager Channel is given itself. Without one, as at first, a channel is on its own. A
    /// reset keeps it, as it keeps the [`ResetLists`], and a [`Checkpoint`] has no part of it.
    ///
    /// A note of a channel with a Manager Channel has in its
    /// [`per_note_bend`](NotePitch::per_note_bend) everything that bends it, and its
    /// [`channel_bend`](NotePitch::channel_bend) is 0:
    ///
    /// - the Pitch Bend of its channel and that of the Manager Channel, each over its own
    ///   sensitivity, added (M1-100 Appendix C.1);
    /// - its pressure, the larger of its own Poly Pressure and the two channels' Channel
    ///   Pressure;
    /// - its Control Change 74 (the Registered Per-Note Controller of the same number), its
    ///   channel's offset by as far as the Manager Channel's is from the centre;
    /// - the [Pitch Control](Self::set_channel_pressure_pitch_control) of its channel's
    ///   routings of that pressure and that controller.
    ///
    /// M1-100 leaves to the maker how two pressures and two Control Changes 74 combine: the
    /// larger and the offset are Max and Add of its Appendix D. It has nothing on MIDI 2.0's
    /// Registered Per-Note Controller 74, which is the note's own and offsets its Control
    /// Change 74 once more, as its Poly Pressure joins the pressures, so that nothing a
    /// sender told is lost.
    ///
    /// After its Note Off a note of a Member Channel keeps what its own channel had, and goes
    /// on following the Manager Channel (M1-100 sections 2.2.6 to 2.2.8). A call that moves
    /// any of this gives a [`PerNote`](Event::PerNote) event for each note it moves; this one
    /// does for the sounding notes of `channel`.
    ///
    /// # Examples
    ///
    /// Member Channel 2 bends two semitones of its range, and its Manager Channel one:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let manager = MidiChannel::MIN;
    /// let member = MidiChannel::new(1).unwrap();
    /// receiver.set_manager(manager, Some(manager));
    /// receiver.set_manager(member, Some(manager));
    /// assert_eq!(receiver.manager(member), Some(manager));
    ///
    /// let on = ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000));
    /// receiver.receive(member, on, 1, |_| None);
    /// receiver.receive(member, ChannelVoice::PitchBend(BendValue::MAX), 2, |_| None);
    /// receiver.receive(manager, ChannelVoice::PitchBend(BendValue::MIN), 3, |_| None);
    /// // Both channels have the default sensitivity of 2 semitones.
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(60.0)));
    /// ```
    pub fn set_manager(&mut self, channel: MidiChannel, manager: Option<MidiChannel>) {
        self.output.begin();
        let pitch = self.channel_parts(channel);
        let readings = self.readings();
        let out = &mut self.output.out;
        self.output
            .per_note
            .set_manager(channel, manager, readings, |event| {
                out.push(Event::PerNote(event));
            });
        self.report_if_moved(channel, pitch);
    }

    /// Returns the channels `manager` manages, itself among them: what a message sent to a
    /// Manager Channel is for. Empty for a channel that manages none.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let manager = MidiChannel::MIN;
    /// let member = MidiChannel::new(1).unwrap();
    /// receiver.set_manager(manager, Some(manager));
    /// receiver.set_manager(member, Some(manager));
    /// assert!(receiver.managed_by(manager).into_iter().eq([manager, member]));
    /// assert!(receiver.managed_by(member).is_empty());
    /// ```
    #[must_use]
    pub fn managed_by(&self, manager: MidiChannel) -> Set<MidiChannel> {
        MidiChannel::all()
            .filter(|&channel| self.manager(channel) == Some(manager))
            .collect()
    }

    /// Returns the Manager Channel [`set_manager`](Self::set_manager) gave `channel`, itself
    /// for a Manager Channel.
    #[must_use]
    pub fn manager(&self, channel: MidiChannel) -> Option<MidiChannel> {
        self.output.per_note.managers().manager(channel.index())
    }

    /// Sets the Pitch Control of `channel` at full Channel Pressure, the destination CA-022
    /// gives Channel Pressure: 0 at first. Which the range is, is yours.
    ///
    /// The channel has its share of it, by its pressure, in its
    /// [`channel_tuning`](NotePitch::channel_tuning). With a [Manager
    /// Channel](Self::set_manager) each note has its own share, by its two channels' pressure.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # use tutti_units::Semitones;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let channel = MidiChannel::MIN;
    /// receiver.set_channel_pressure_pitch_control(channel, Semitones::new(2.0));
    /// receiver.receive(channel, ChannelVoice::ChannelPressure(ControlValue::MAX), 1, |_| None);
    /// assert_eq!(receiver.channel_pitch(channel), Semitones::new(2.0));
    /// ```
    pub fn set_channel_pressure_pitch_control(&mut self, channel: MidiChannel, at_full: Semitones) {
        self.output.begin();
        let before = self.channel_parts(channel);
        self.pressure_at_full[channel.index()] = at_full;
        self.report_if_moved(channel, before);
        self.follow_channel(channel);
    }

    /// Returns what
    /// [`set_channel_pressure_pitch_control`](Self::set_channel_pressure_pitch_control) last
    /// gave `channel`, 0 until then.
    #[must_use]
    pub fn channel_pressure_pitch_control(&self, channel: MidiChannel) -> Semitones {
        self.pressure_at_full[channel.index()]
    }

    /// Says where the Control Change 74 of `channel` is while a routing keeps it from its own
    /// job, and what Pitch Control it adds; `None` when it is not routed. The controller keeps
    /// in the channel's [settings](Self::channel) the value it had before.
    ///
    /// The Pitch Control is in the channel's [`channel_tuning`](NotePitch::channel_tuning),
    /// and with a [Manager Channel](Self::set_manager) in each note's own bend, by the
    /// position its two channels give it ([`note_routed_timbre`](Self::note_routed_timbre)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver, RoutedTimbre};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::ControlValue;
    /// # use tutti_units::Semitones;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let channel = MidiChannel::MIN;
    /// let routed = RoutedTimbre {
    ///     pitch_at_full: Semitones::new(-2.0),
    ///     position: ControlValue::MAX,
    /// };
    /// receiver.set_routed_timbre(channel, Some(routed));
    /// assert_eq!(receiver.channel_pitch(channel), Semitones::new(-2.0));
    /// ```
    pub fn set_routed_timbre(&mut self, channel: MidiChannel, timbre: Option<RoutedTimbre>) {
        self.output.begin();
        let before = self.channel_parts(channel);
        self.routed_timbre[channel.index()] = timbre;
        self.report_if_moved(channel, before);
        self.follow_channel(channel);
    }

    /// Returns what [`set_routed_timbre`](Self::set_routed_timbre) last gave `channel`.
    #[must_use]
    pub fn routed_timbre(&self, channel: MidiChannel) -> Option<RoutedTimbre> {
        self.routed_timbre[channel.index()]
    }

    /// Returns where the routed Control Change 74 of note `id` is: its channel's, or with a
    /// [Manager Channel](Self::set_manager) what its two channels give it. `None` where its
    /// channel does not route it.
    #[must_use]
    pub fn note_routed_timbre(&self, id: Id) -> Option<ControlValue> {
        let (address, number) = self.locate(id)?;
        let routed = self.routed_timbre[address.channel.index()]?;
        let combined = self.output.per_note.note_combined(address, number, id);
        Some(combined.map_or(routed.position, |combined| combined.position))
    }

    /// Returns the [Master Tuning](Self::set_master_tuning) that moves the notes of `channel`: 0
    /// until it is set, and on a channel it does not move.
    ///
    /// See the example on [`set_master_tuning`](Self::set_master_tuning).
    #[must_use]
    pub fn master_tuning(&self, channel: MidiChannel) -> Semitones {
        if self.master_tuned.contains(channel) {
            self.master_tuning
        } else {
            Semitones::new(0.0)
        }
    }

    /// Releases note `id` by a rule of your own.
    ///
    /// No pedal keeps it down and its key counts as up
    /// ([`midi1::receiver::Receiver::release`](tutti_midi1::receiver::Receiver::release)). It
    /// still sounds until you call [`end`](Self::end).
    ///
    /// # Examples
    ///
    /// A note that takes no Note Off:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive(channel, on, 1, |_| None);
    /// receiver.release(1);
    /// // Its release is still sounding.
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(60.0)));
    /// receiver.end(1);
    /// assert_eq!(receiver.pitch(1), None);
    /// ```
    pub fn release(&mut self, id: Id) {
        self.notes.release(id);
        if let Some((address, _)) = self.locate(id) {
            self.output.per_note.let_go(address, id);
        }
    }

    /// Ends the sound of note `id` at once by a rule of your own
    /// ([`midi1::receiver::Receiver::stop`](tutti_midi1::receiver::Receiver::stop)). It has no
    /// values after this, and there is no [`end`](Self::end) to call.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// receiver.receive(channel, ChannelVoice::note_on(key, Velocity::new(0x8000)), 1, |_| None);
    /// receiver.stop(1);
    /// assert_eq!(receiver.pitch(1), None);
    /// ```
    pub fn stop(&mut self, id: Id) {
        if let Some((address, number)) = self.locate(id) {
            self.output.per_note.end(address, number, id);
        }
        self.notes.stop(id);
    }

    /// Says that note `id` is fading out by a rule of your own
    /// ([`midi1::receiver::Receiver::stop_fading`](tutti_midi1::receiver::Receiver::stop_fading)).
    ///
    /// The note rules then treat it as silent: no later note takes it over and no glide moves
    /// it. It still follows its number's per-note values until [`end`](Self::end) (M2-104
    /// section 7.4.5), unless it is dropped to make room for notes of other numbers
    /// ([`NoteEvent::Dropped`]), and All Sound Off still stops it.
    ///
    /// You must call `end` when the sound ends. A note never ended is counted in
    /// [`losses`](Self::losses) when it is forgotten to make room.
    ///
    /// # Examples
    ///
    /// A fading note keeps its pitch until you end it:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_units::Semitones;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// receiver.receive(channel, ChannelVoice::note_on(key, Velocity::new(0x8000)), 1, |_| None);
    /// receiver.stop_fading(1);
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(60.0)));
    /// receiver.end(1);
    /// assert_eq!(receiver.pitch(1), None);
    /// ```
    pub fn stop_fading(&mut self, id: Id) {
        if let Some((address, _)) = self.locate(id) {
            self.output.per_note.let_go(address, id);
        }
        self.notes.stop_fading(id);
    }

    /// Records a Note Off that you do not pass to [`receive`](Self::receive), as for a General MIDI
    /// drum channel.
    ///
    /// The note goes on as before. Because its Note Off has arrived, making room by dropping it for
    /// a later strike of the same note number is not counted as a loss (M2-104 section 7.4.5).
    ///
    /// # Examples
    ///
    /// A drum plays on after its key is let go:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(channel, on, 1, |_| None);
    /// receiver.receive_ignored_note_off(channel, key);
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(60.0)));
    /// ```
    pub fn receive_ignored_note_off(&mut self, channel: MidiChannel, key: NoteNumber) {
        if let Some(read) = self.notes.voice_channel(channel) {
            self.output
                .per_note
                .receive_ignored_note_off(Address::from(read), key);
        }
    }

    /// Tells the receiver that the sound of note `id` has ended.
    ///
    /// Nothing reaches the note after this. A key that is still down stays down, with no sound.
    /// Call it for the `from` of a Retarget or Retrigger event too, once nothing of it sounds.
    ///
    /// The [`release`](Self::release) example shows it.
    pub fn end(&mut self, id: Id) {
        if let Some((address, number)) = self.locate(id) {
            self.output.per_note.end(address, number, id);
        }
        self.notes.end(id);
    }

    /// Lets the damper pedal of `channel` catch its releasing notes again
    /// ([`midi1::receiver::Receiver::recapture`](tutti_midi1::receiver::Receiver::recapture)).
    ///
    /// # Examples
    ///
    /// Pressing the pedal just after the key is let go, then catching the note:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(channel, on, 1, |_| None);
    /// receiver.receive(channel, off, 2, |_| None);
    /// receiver.receive(channel, pedal_down, 3, |_| None);
    /// receiver.recapture(channel);
    /// let events: Vec<_> = core::iter::from_fn(|| receiver.next_event()).collect();
    /// assert_eq!(events, [Event::Note(midi1::Event::Recapture(1))]);
    /// ```
    pub fn recapture(&mut self, channel: MidiChannel) {
        self.output.begin();
        let read = self.notes.voice_channel(channel).unwrap_or(channel);
        self.apply_notes(read, &|_, _| Semitones::new(0.0), |notes| {
            (None, notes.recapture(channel))
        });
    }

    /// Stops any Note Off from ending note `id`
    /// ([`midi1::receiver::Receiver::ignore_note_off`](tutti_midi1::receiver::Receiver::ignore_note_off)).
    ///
    /// # Examples
    ///
    /// The Note Off no longer ends the note:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(channel, on, 1, |_| None);
    /// receiver.ignore_note_off(1);
    /// assert_eq!(receiver.receive(channel, off, 2, |_| None), None);
    /// ```
    pub fn ignore_note_off(&mut self, id: Id) {
        self.notes.ignore_note_off(id);
    }

    /// Gives `channel` a Pitch Bend Sensitivity that no RPN 0 of its own set, as an MPE
    /// Configuration Message does for the channels of a zone. It is otherwise as RPN 0 of that
    /// value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// use tutti_midi_receiver::midi1::parameter_number::PitchBendSensitivity;
    ///
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::new(0).unwrap(), config);
    /// let channel = MidiChannel::new(1).unwrap();
    /// let range = PitchBendSensitivity::from_semitones(U7::new(48).unwrap());
    /// receiver.set_pitch_bend_sensitivity(channel, range);
    /// assert_eq!(receiver.channel(channel).pitch_bend_sensitivity(), Semitones::new(48.0));
    /// ```
    pub fn set_pitch_bend_sensitivity(
        &mut self,
        channel: MidiChannel,
        sensitivity: PitchBendSensitivity,
    ) {
        self.output.begin();
        let Some(read) = self.notes.voice_channel(channel) else {
            return;
        };
        let value = ControlValue::from(sensitivity.to_data_entry());
        self.set_registered_value(read, Rpn::PITCH_BEND_SENSITIVITY, value);
        self.follow_channel(read);
    }

    /// Puts the Basic Channel of `channel` in Mono (one note at a time) or Poly. A change of
    /// mode releases its notes, as a mode message does
    /// ([`midi1::receiver::Receiver::set_mode_settings`](tutti_midi1::receiver::Receiver::set_mode_settings)).
    ///
    /// # Examples
    ///
    /// In Mono, a second key takes over from the first:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.set_mono(channel, true);
    /// receiver.receive(channel, on, 1, |_| None);
    /// let other = ChannelVoice::note_on(NoteNumber::new(64).unwrap(), Velocity::new(0x8000));
    /// receiver.receive(channel, other, 2, |_| None);
    /// let events: Vec<_> = core::iter::from_fn(|| receiver.next_event()).collect();
    /// assert!(events.iter().any(|event| matches!(
    ///     event,
    ///     Event::Note(midi1::Event::Retrigger { from: 1, .. } | midi1::Event::Retarget { from: 1, .. })
    /// )));
    /// ```
    pub fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        const ONE: NumberOfChannels = NumberOfChannels::new(1).unwrap();
        let mut settings = self.notes.mode_settings(channel);
        settings.mono = mono.then(|| settings.mono.unwrap_or(ONE));
        let basic = match self.config.channel_notes.basic_channels {
            midi1::BasicChannels::Each { .. } => channel,
            midi1::BasicChannels::One(one) => one.channel,
        };
        self.output.begin();
        self.apply_notes(basic, &|_, _| Semitones::new(0.0), |notes| {
            (None, notes.set_mode_settings(channel, settings))
        });
    }

    /// Returns what `channel` starts with: [`Config::start`], until
    /// [`set_start`](Self::set_start) gives it another.
    ///
    /// # Examples
    ///
    /// See the example on [`reset_channel`](Self::reset_channel).
    #[must_use]
    pub fn start(&self, channel: MidiChannel) -> &ChannelSettings {
        &self.starts[channel.index()]
    }

    /// Gives `channel` another start, for a layer whose channels do not start alike, or whose
    /// start moves with the status of the device.
    ///
    /// What the channel was told since it last started stays; all else reads as `start` does.
    /// A channel pitch this moves is reported. A chase, Reset All Controllers and
    /// [`reset_channel`](Self::reset_channel) go by this start from here on, until
    /// [`reset`](Self::reset) gives every channel [`Config::start`] again.
    ///
    /// # Examples
    ///
    /// See the example on [`reset_channel`](Self::reset_channel).
    pub fn set_start(&mut self, channel: MidiChannel, start: &ChannelSettings) {
        self.output.begin();
        let pitch = self.channel_parts(channel);
        let index = channel.index();
        let told = self.channels[index];
        let mut start = *start;
        self.config.leave_out_coarse_tuning(channel, &mut start);
        let mut now = start;
        for item in self.moved[index].iter() {
            now.copy_item(&told, item);
        }
        self.starts[index] = start;
        self.own_starts.insert(channel);
        self.channels[index] = now;
        self.send_per_note_sensitivity(channel);
        self.report_if_moved(channel, pitch);
        self.follow_channel(channel);
    }

    /// Takes the channel starts of `from`, which has this receiver's configuration.
    fn take_starts<T: Copy + Eq + core::hash::Hash>(&mut self, from: &Receiver<T>) {
        for channel in self.own_starts.union(from.own_starts) {
            self.starts[channel.index()] = from.starts[channel.index()];
        }
        self.own_starts = from.own_starts;
        for channel in MidiChannel::all() {
            let index = channel.index();
            self.config
                .leave_out_coarse_tuning(channel, &mut self.starts[index]);
            self.config
                .leave_out_coarse_tuning(channel, &mut self.channels[index]);
        }
    }

    /// The channels that this receiver and `other` start alike.
    fn starts_alike<T: Copy + Eq + core::hash::Hash>(
        &self,
        other: &Receiver<T>,
    ) -> Set<MidiChannel> {
        let same_config = self.config.start == other.config.start
            && self.config.coarse_tuning_channels == other.config.coarse_tuning_channels;
        let own = self.own_starts.union(other.own_starts);
        MidiChannel::all()
            .filter(|&channel| {
                (same_config && !own.contains(channel))
                    || self.starts[channel.index()] == other.starts[channel.index()]
            })
            .collect()
    }

    /// Puts `channel` back to its [start](Self::start), and forgets what it was told.
    ///
    /// It is for layers that return a device to some status. Notes, pedals, modes and per-note
    /// values stay. A channel pitch this moves is reported. [`chase`](Self::chase) still writes
    /// the difference from a new receiver of this configuration.
    ///
    /// # Examples
    ///
    /// Giving a channel a wider Pitch Bend Sensitivity of 12 semitones:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// let wide = ChannelSettings::DEFAULT.with_pitch_bend_sensitivity(Semitones::new(12.0));
    /// receiver.set_start(channel, &wide);
    /// receiver.reset_channel(channel);
    /// receiver.receive(channel, bend, 1, |_| None);
    /// assert_eq!(receiver.channel_pitch(channel), Semitones::new(12.0));
    /// ```
    pub fn reset_channel(&mut self, channel: MidiChannel) {
        self.output.begin();
        let pitch = self.channel_parts(channel);
        self.channels[channel.index()] = self.starts[channel.index()];
        self.moved[channel.index()] = ItemSet::EMPTY;
        self.stated[channel.index()] = ItemSet::EMPTY;
        self.notes_reset[channel.index()] = Set::EMPTY;
        for owner in Parameter::owners(channel.index()) {
            self.parameters.clear(owner);
        }
        self.send_per_note_sensitivity(channel);
        self.report_if_moved(channel, pitch);
        self.follow_channel(channel);
    }

    /// Forgets what `channel` was told.
    ///
    /// It is for a receiver that keeps a record of a target whose channel may have changed with
    /// no message to show it. A [paced chase](Self::chase_paced) against it then writes all the
    /// source was told on `channel`, also what the record had already. The channel's settings
    /// stay as the record has them; its parameter values and per-note values are dropped, since
    /// nothing marks them.
    ///
    /// The whole receiver, and not only `channel`, is from then on one that an instrument with an
    /// unknown start made ([`has_unknown_start`](Self::has_unknown_start)).
    ///
    /// Where anything may have changed, use [`forget_instrument`](Self::forget_instrument):
    /// forgetting every channel keeps what is set for the whole instrument, and how many
    /// messages that put values back the target was sent.
    ///
    /// # Examples
    ///
    /// See the example on [`Checkpoint::forget_channel`].
    pub fn forget_channel(&mut self, channel: MidiChannel) {
        let index = channel.index();
        self.moved[index] = ItemSet::EMPTY;
        self.stated[index] = ItemSet::EMPTY;
        let start = *self.start(channel);
        self.channels[index].forget_told(&start);
        for owner in Parameter::owners(index) {
            self.parameters.clear(owner);
        }
        self.output.per_note.clear_channel(Address {
            group: self.group,
            channel,
        });
        self.is_start_unknown = true;
    }

    /// Resets the settings of `channel` as Reset All Controllers does (RP-015), but leaves the
    /// pedals and switches.
    ///
    /// Each stored Poly Pressure becomes 0, and the pedals and switches keep their values and the
    /// notes go on. It suits a channel whose pedals another channel controls, as in an MPE zone.
    ///
    /// # Examples
    ///
    /// The Pitch Bend goes back to rest, and the pedal stays down:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(channel, bend, 1, |_| None);
    /// receiver.receive(channel, pedal_down, 2, |_| None);
    /// receiver.reset_controllers(channel);
    /// assert_eq!(receiver.channel_pitch(channel), Semitones::new(0.0));
    /// assert!(receiver.channel_notes().is_damper_down(channel));
    /// ```
    pub fn reset_controllers(&mut self, channel: MidiChannel) {
        self.output.begin();
        // A pedal that stays down keeps the value it was told.
        let index = channel.index();
        let before = self.channels[index];
        self.reset_values(channel, ControlValue::MIN);
        for controller in SWITCH_CONTROLLERS {
            self.channels[index].copy_controller(&before, controller);
        }
        self.follow_channel(channel);
    }

    /// Stops every note of `channel` and forgets its pedals, mode and per-note values.
    ///
    /// Its settings stay; [`reset_channel`](Self::reset_channel) returns those. The notes are
    /// handled as
    /// [`midi1::receiver::Receiver::clear_channel`](tutti_midi1::receiver::Receiver::clear_channel)
    /// does. Each sounding note is a [`Stop`](tutti_midi1::receiver::Event::Stop) event, and the
    /// channel's pitch follows. The Master Tuning, which is the device's, stays.
    ///
    /// # Examples
    ///
    /// Every sounding note is stopped:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(channel, on, 1, |_| None);
    /// receiver.clear_channel(channel);
    /// let events: Vec<_> = core::iter::from_fn(|| receiver.next_event()).collect();
    /// assert_eq!(events[0], Event::Note(midi1::Event::Stop(1)));
    /// ```
    pub fn clear_channel(&mut self, channel: MidiChannel) {
        self.output.begin();
        let before = self.channel_parts(channel);
        let address = Address::from(channel);
        self.apply_notes(channel, &|_, _| Semitones::new(0.0), |notes| {
            (None, notes.clear_channel(channel))
        });
        self.output.out.push(Event::SoundOff { channel });
        self.output.per_note.clear_channel(address);
        self.send_per_note_sensitivity(channel);
        self.pitch_control[channel.index()] = Semitones::new(0.0);
        self.pressure_at_full[channel.index()] = Semitones::new(0.0);
        self.routed_timbre[channel.index()] = None;
        self.report_if_moved(channel, before);
        self.follow_channel(channel);
    }

    /// Gives `to` the settings and pedals of `from`, but not its notes.
    ///
    /// That is its [`ChannelSettings`] (the tuning selection and SoundFont's NRPN values among it),
    /// and each pedal and switch (CC 64 to 69) down or up as `from` has it. A lifted one releases
    /// what it alone kept down on `to`, and a Sostenuto pedal pressed here catches the keys down on
    /// `to`. It is for a layer that makes `to` one instrument with `from`, as an MPE zone does a
    /// channel that enters it. `tuning` is as in [`receive_tuned`](Self::receive_tuned).
    ///
    /// Not copied: the notes, the modes, the note a Portamento Control named, the per-note values
    /// and Per-Note Pitch Bend Sensitivity (RPN 00/07), the Master Tuning and the Pitch Control.
    /// With Omni on (the receiver listens to every channel as one), both are read as one channel
    /// and nothing changes.
    ///
    /// # Examples
    ///
    /// The second channel takes Pitch Bend of the first:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(channel, bend, 1, |_| None);
    /// let second = MidiChannel::new(1).unwrap();
    /// receiver.copy_channel(channel, second, |_, _| Semitones::new(0.0));
    /// assert_eq!(receiver.channel_pitch(second), Semitones::new(2.0));
    /// ```
    pub fn copy_channel(
        &mut self,
        from: MidiChannel,
        to: MidiChannel,
        tuning: impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        self.output.begin();
        if let Some(source) = self.notes.voice_channel(from)
            && let Some(read) = self.notes.voice_channel(to)
            && source != read
        {
            let before = self.channel_parts(read);
            self.apply_notes(read, &tuning, |notes| (None, notes.copy_channel(from, to)));
            self.channels[read.index()] = self.channels[source.index()];
            self.config
                .leave_out_coarse_tuning(read, &mut self.channels[read.index()]);
            // What differs from this channel's own start is written, for a chase to see.
            self.channels[read.index()].write_differences(&self.starts[read.index()]);
            self.moved[read.index()] = self.moved[source.index()];
            self.stated[read.index()] = self.stated[source.index()];
            self.notes_reset[read.index()] = self.notes_reset[source.index()];
            let owners = Parameter::owners(source.index());
            for (from, to) in owners.into_iter().zip(Parameter::owners(read.index())) {
                let refused = self.parameters.copy_owner(from, to);
                self.refused += Losses::lost(refused);
            }
            self.send_per_note_sensitivity(read);
            self.report_if_moved(read, before);
            self.follow_channel(read);
        }
    }

    /// Returns the group given to [`new`](Self::new), which the packets a chase writes carry.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::receiver as midi1;
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// let receiver = Receiver::<u32>::new(Group::new(3).unwrap(), config);
    /// assert_eq!(receiver.group(), Group::new(3).unwrap());
    /// ```
    #[must_use]
    pub fn group(&self) -> Group {
        self.group
    }

    /// Returns the registered parameter that the MIDI 1.0 input of `channel` has selected.
    ///
    /// It is for a layer that keeps a parameter's value itself, and so works out a Data Increment
    /// or Decrement of it before [`translate`](Self::translate) would.
    ///
    /// # Examples
    ///
    /// Two Control Changes select registered parameter 0, the Pitch Bend Sensitivity:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// use tutti_midi_receiver::midi1::channel_voice::Message;
    ///
    /// for controller in [101, 100] {
    ///     let select = Message::ControlChange {
    ///         controller: ControllerNumber::new(controller).unwrap(),
    ///         value: U7::MIN,
    ///     };
    ///     receiver.translate(channel, select);
    /// }
    /// let rpn = receiver.selected_registered(channel);
    /// assert_eq!(rpn, Some(tutti_midi_receiver::midi1::parameter_number::Rpn::PITCH_BEND_SENSITIVITY));
    /// ```
    #[must_use]
    pub fn selected_registered(&self, channel: MidiChannel) -> Option<Rpn> {
        self.translator.selected_registered(Address {
            group: self.group,
            channel,
        })
    }

    /// Turns off every voice of every channel, as
    /// [`midi1::receiver::Receiver::turn_voices_off`](tutti_midi1::receiver::Receiver::turn_voices_off)
    /// does for one.
    ///
    /// Call it when a port's Active Sensing (a heartbeat message) stops.
    ///
    /// The damper and sostenuto pedals that come up do so in the channel's settings too: CC 64
    /// and 66 read off where they read on, and [`take_changes`](Self::take_changes) names them
    /// and their channels,
    /// so that nothing above has to lift them by hand. The other switches stay.
    ///
    /// The return says which pedal came up on which channel.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let damper = ControllerNumber::DAMPER_PEDAL;
    /// let down = ChannelVoice::control_change(damper, ControlValue::MAX);
    /// receiver.receive(MidiChannel::MIN, down, 1, |_| None);
    /// let lifted = receiver.turn_voices_off();
    /// assert!(lifted.damper.contains(MidiChannel::MIN) && lifted.sostenuto.is_empty());
    /// assert_eq!(receiver.channel(MidiChannel::MIN).controller(damper), ControlValue::MIN);
    /// ```
    pub fn turn_voices_off(&mut self) -> LiftedPedals {
        self.output.begin();
        let mut lifted = LiftedPedals::default();
        for channel in MidiChannel::all() {
            self.apply_notes(channel, &|_, _| Semitones::new(0.0), |notes| {
                (None, notes.turn_voices_off(channel))
            });
            for (pedal, channels) in [
                (ControllerNumber::DAMPER_PEDAL, &mut lifted.damper),
                (ControllerNumber::SOSTENUTO, &mut lifted.sostenuto),
            ] {
                let settings = &self.channels[channel.index()];
                if settings.controller(pedal).to_u7().is_on() {
                    self.set_controller(channel, pedal, ControlValue::MIN);
                    channels.insert(channel);
                }
            }
        }
        lifted
    }

    /// Returns where the MIDI 1.0 input stands, for
    /// [`restore_parser_state`](Self::restore_parser_state).
    ///
    /// See the example on [`restore_parser_state`](Self::restore_parser_state).
    #[must_use]
    pub fn parser_state(&self) -> ParserState {
        ParserState {
            translator: self.translator.group_channels(self.group),
            soundfont: self.soundfont,
        }
    }

    /// Puts the MIDI 1.0 input where `state` was read, from this receiver or another.
    ///
    /// No note, value or [loss](Self::losses) changes. A Data Entry half that was waiting here is
    /// dropped with the stream it belonged to.
    ///
    /// # Examples
    ///
    /// A second receiver picks up a selection made halfway through a stream:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// use tutti_midi_receiver::midi1::channel_voice::Message;
    ///
    /// for controller in [101, 100] {
    ///     let select = Message::ControlChange {
    ///         controller: ControllerNumber::new(controller).unwrap(),
    ///         value: U7::MIN,
    ///     };
    ///     receiver.translate(channel, select);
    /// }
    /// let mut late = Receiver::<u32>::new(Group::MIN, config);
    /// late.restore_parser_state(&receiver.parser_state());
    /// assert_eq!(late.selected_registered(channel), receiver.selected_registered(channel));
    /// assert!(late.selected_registered(channel).is_some());
    /// ```
    pub fn restore_parser_state(&mut self, state: &ParserState) {
        self.translator
            .set_group_channels(self.group, &state.translator);
        self.soundfont = state.soundfont;
    }

    /// Takes a snapshot of what it has been told apart from its notes, for
    /// [`restore`](Self::restore).
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        let mut checkpoint = Checkpoint::new(self.config);
        self.write_checkpoint(&mut checkpoint.record);
        checkpoint
    }

    /// Writes what a checkpoint keeps into `checkpoint`, which has this receiver's room.
    fn write_checkpoint(&self, record: &mut Receiver<u8>) {
        let Self {
            group,
            config: _,
            notes,
            channels,
            starts: _,
            own_starts: _,
            moved,
            stated,
            put_backs,
            notes_reset,
            start_modes: _,
            master_tuning,
            master_tuned,
            pitch_control,
            pressure_at_full,
            routed_timbre,
            translator: _,
            soundfont: _,
            reset_lists: _,
            parameters,
            is_start_unknown: _,
            refused: _,
            system,
            output,
        } = self;
        record.group = *group;
        // The capacities are equal, so both copies are taken.
        record.parameters.copy_from(parameters);
        record.output.per_note.restore(
            output.per_note.stored(),
            channels.map(|settings| settings.per_note_pitch_bend_sensitivity()),
            output.per_note.pressure_ranges(),
        );
        record.notes.restore(&notes.checkpoint());
        record.channels = *channels;
        record.take_starts(self);
        record.moved = *moved;
        record.stated = *stated;
        record.put_backs = *put_backs;
        record.notes_reset = *notes_reset;
        record.master_tuning = *master_tuning;
        record.master_tuned = *master_tuned;
        record.pitch_control = *pitch_control;
        record.pressure_at_full = *pressure_at_full;
        record.routed_timbre = *routed_timbre;
        record.system = *system;
        record.restore_parser_state(&self.parser_state());
    }

    /// Returns whether `checkpoint` has the room of this receiver, without which neither
    /// [`restore`](Self::restore) nor [`checkpoint_into`](Self::checkpoint_into) takes it.
    ///
    /// It is for a layer that restores more than this receiver, and is to change nothing when
    /// any part cannot be taken.
    ///
    /// # Examples
    ///
    /// See the example on [`restore`](Self::restore).
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`], naming the room that differs.
    pub fn check_capacity(&self, checkpoint: &Checkpoint) -> Result<(), CapacityMismatch> {
        self.check_record(&checkpoint.record)
    }

    /// [`check_capacity`](Self::check_capacity) of a receiver a layer keeps as its
    /// [record](ChaseRecord).
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `record` has other room.
    ///
    /// # Examples
    ///
    /// See the example on [`copy_to_record`](Self::copy_to_record).
    pub fn check_record(&self, record: &Receiver<u8>) -> Result<(), CapacityMismatch> {
        let room = &record.config;
        if room.parameters != self.config.parameters {
            return Err(CapacityMismatch::Parameters {
                checkpoint: room.parameters,
                receiver: self.config.parameters,
            });
        }
        if room.per_note_values != self.config.per_note_values {
            return Err(CapacityMismatch::PerNoteValues {
                checkpoint: room.per_note_values,
                receiver: self.config.per_note_values,
            });
        }
        Ok(())
    }

    /// Writes what [`checkpoint`](Self::checkpoint) returns into `checkpoint`, allocating
    /// nothing.
    ///
    /// See the example on [`Checkpoint::new`].
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `checkpoint` has other room. It is then as it was.
    pub fn checkpoint_into(&self, checkpoint: &mut Checkpoint) -> Result<(), CapacityMismatch> {
        self.check_capacity(checkpoint)?;
        self.write_checkpoint(&mut checkpoint.record);
        Ok(())
    }

    /// Stops every note and puts the receiver back as it was when `checkpoint` was taken.
    ///
    /// Use it when playback jumps to another place. The checkpoint must come from a receiver built
    /// with the same [`Config`].
    ///
    /// Each sounding note, and each sound still fading, is a
    /// [`Stop`](tutti_midi1::receiver::Event::Stop) event, and each Note Number has the per-note
    /// values it had. No other event says what moved, so read each channel's pitch and settings
    /// again.
    /// [`losses`](Self::losses) stay. It does not allocate.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// let before = receiver.checkpoint();
    /// let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// receiver.receive(channel, on, 1, |_| None);
    /// receiver.receive(channel, bend, 2, |_| None);
    /// assert_eq!(receiver.channel_pitch(channel), Semitones::new(2.0));
    ///
    /// receiver.restore(&before)?;
    /// assert_eq!(receiver.pitch(1), None);
    /// assert_eq!(receiver.channel_pitch(channel), Semitones::new(0.0));
    /// assert_eq!(receiver.check_capacity(&before), Ok(()));
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `checkpoint` has other room. Nothing is then changed.
    pub fn restore(&mut self, checkpoint: &Checkpoint) -> Result<(), CapacityMismatch> {
        self.restore_record(&checkpoint.record)
    }

    /// Writes what a [`checkpoint`](Self::checkpoint) keeps into `record`, a receiver a layer
    /// keeps as its [record](ChaseRecord). It allocates nothing but what the note rules'
    /// checkpoint does.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `record` has other room than this receiver. Nothing is written.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// source.receive(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// let mut record = Receiver::<u8>::new(Group::MIN, config);
    /// source.copy_to_record(&mut record)?;
    /// let mut back = Receiver::<u32>::new(Group::MIN, config);
    /// back.restore_record(&record)?;
    /// assert_eq!(back.checkpoint(), source.checkpoint());
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    pub fn copy_to_record(&self, record: &mut Receiver<u8>) -> Result<(), CapacityMismatch> {
        self.check_record(record)?;
        self.write_checkpoint(record);
        Ok(())
    }

    /// [`restore`](Self::restore) from a receiver a layer keeps as its [record](ChaseRecord).
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `record` has other room than this receiver. Nothing changes.
    ///
    /// # Examples
    ///
    /// See the example on [`copy_to_record`](Self::copy_to_record).
    pub fn restore_record(&mut self, record: &Receiver<u8>) -> Result<(), CapacityMismatch> {
        self.check_record(record)?;
        // Every field is named, so that a new one does not compile until it is placed here.
        let Receiver {
            group: _,
            config: _,
            notes,
            channels,
            starts: _,
            own_starts: _,
            moved,
            stated,
            put_backs,
            notes_reset,
            start_modes: _,
            master_tuning,
            master_tuned,
            pitch_control,
            pressure_at_full,
            routed_timbre,
            translator: _,
            soundfont: _,
            reset_lists: _,
            parameters,
            is_start_unknown: _,
            refused: _,
            system,
            output: kept,
        } = record;
        let Output {
            per_note,
            out: _,
            given: _,
            changes: _,
        } = kept;
        self.parameters.copy_from(parameters);
        self.output.begin();
        let stops = self.notes.restore(&notes.checkpoint());
        self.output
            .out
            .extend(stops.iter().filter_map(|&event| match event {
                midi1::Event::Stop(id) => Some(Event::Note(midi1::Event::Stop(id))),
                _ => None,
            }));
        self.channels = *channels;
        self.take_starts(record);
        self.moved = *moved;
        self.stated = *stated;
        self.put_backs = *put_backs;
        self.notes_reset = *notes_reset;
        self.master_tuning = *master_tuning;
        self.master_tuned = *master_tuned;
        self.pitch_control = *pitch_control;
        self.pressure_at_full = *pressure_at_full;
        self.routed_timbre = *routed_timbre;
        self.system = *system;
        // The translator and the SoundFont selections, as the record's Group reads them.
        self.restore_parser_state(&record.parser_state());
        self.output.per_note.restore(
            per_note.stored(),
            self.channels
                .map(|settings| settings.per_note_pitch_bend_sensitivity()),
            per_note.pressure_ranges(),
        );
        self.sound_off_every_channel();
        self.follow_every_channel();
        Ok(())
    }

    /// Forgets every note, key and pedal position, and keeps the modes, switches, channel settings
    /// and per-note values.
    pub fn forget_notes(&mut self) {
        self.notes.forget_notes();
        self.output.per_note.end_all();
    }

    /// Returns how often the channels were put back, and by what, the kinds of the layers
    /// above among them.
    #[must_use]
    pub fn put_backs(&self) -> &PutBacks {
        &self.put_backs
    }

    /// Sets what [`put_backs`](Self::put_backs) returns: for a record, and for a layer above
    /// that resets this receiver for a message and keeps them.
    pub fn set_put_backs(&mut self, put_backs: PutBacks) {
        self.put_backs = put_backs;
    }

    /// Counts one more of `kind`, as reading its message does, for a layer above.
    pub fn count_put_back(&mut self, kind: PutBack) {
        self.put_backs.count_one(kind);
    }

    /// Returns to the state [`new`](Self::new) gave, keeping [`losses`](Self::losses).
    /// For a target that others have sent to since, which may stand anywhere, call
    /// [`forget_instrument`](Self::forget_instrument) in its place.
    pub fn reset(&mut self) {
        // Every field is named, so that a new one does not compile until it is placed here.
        let Self {
            group: _,
            config,
            notes,
            channels,
            starts,
            own_starts,
            moved,
            stated,
            put_backs,
            notes_reset,
            start_modes: _,
            master_tuning,
            master_tuned,
            pitch_control,
            pressure_at_full,
            routed_timbre,
            translator,
            soundfont,
            reset_lists: _,
            parameters,
            is_start_unknown: _,
            refused: _,
            system,
            output,
        } = self;
        output.begin();
        notes.reset();
        *channels = config.starts();
        for channel in core::mem::take(own_starts) {
            starts[channel.index()] = channels[channel.index()];
        }
        parameters.clear_all();
        *moved = [ItemSet::EMPTY; 16];
        *stated = [ItemSet::EMPTY; 16];
        // A receiver reset by its caller reads a new song, which has put nothing back.
        *put_backs = PutBacks::default();
        *notes_reset = [Set::EMPTY; 16];
        output.per_note.clear();
        translator.reset();
        *soundfont = [Selector::NONE; 16];
        *master_tuning = Semitones::new(0.0);
        *master_tuned = Set::from_iter(MidiChannel::all());
        *pitch_control = [Semitones::new(0.0); 16];
        *pressure_at_full = [Semitones::new(0.0); 16];
        *routed_timbre = [None; 16];
        *system = System::default();
        self.sound_off_every_channel();
        self.follow_every_channel();
    }

    /// Forgets all the receiver was told, as one that keeps a record of a target does where
    /// anything may have been sent there: [`reset`](Self::reset), and from then on the
    /// receiver is one that an instrument with an unknown start made
    /// ([`has_unknown_start`](Self::has_unknown_start)). It allocates nothing.
    ///
    /// See [`Checkpoint::forget_instrument`].
    ///
    /// What [`set_start`](Self::set_start) said is lost with it: say it again afterwards.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::receiver as midi1;
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut record = Receiver::<u8>::new(Group::MIN, config);
    /// record.forget_instrument();
    /// assert!(record.has_unknown_start());
    /// ```
    pub fn forget_instrument(&mut self) {
        self.reset();
        self.is_start_unknown = true;
    }

    /// Takes one System Common message: a quarter frame, a Song Position Pointer or a Song
    /// Select is kept, and a Tune Request is not the receiver's. Nothing else changes, and no
    /// event is given.
    ///
    /// # Examples
    ///
    /// See the example on [`System`].
    pub fn receive_system(&mut self, message: Common) {
        self.system.receive(message);
    }

    /// Returns what the System Common messages told.
    #[must_use]
    pub fn system(&self) -> System {
        self.system
    }

    /// Returns the note rules' state: the keys down, the notes sounding, what keeps each, the
    /// modes, pedals and switches.
    #[must_use]
    pub fn channel_notes(&self) -> &midi1::Receiver<Id, NoteData> {
        &self.notes
    }

    /// Returns what `channel` has been told apart from its notes. With Omni on, only the Basic
    /// Channel is told anything.
    ///
    /// # Examples
    ///
    /// After Pitch Bend moves, the channel remembers it:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(channel, bend, 1, |_| None);
    /// assert_eq!(receiver.channel(channel).pitch(), Semitones::new(2.0));
    /// ```
    #[must_use]
    pub fn channel(&self, channel: MidiChannel) -> &ChannelSettings {
        &self.channels[channel.index()]
    }

    /// Returns how far the notes of `channel` sound from their own pitches.
    ///
    /// It is the Pitch Bend over its sensitivity, the Channel Tuning, the
    /// [Master Tuning](Self::master_tuning) and the [Pitch Control](Self::pitch_control). With
    /// a [Manager Channel](Self::set_manager) the bend, and the Pitch Control of its Channel
    /// Pressure and routed Control Change 74, are each note's own and not in this.
    ///
    /// See the example on [`restore`](Self::restore).
    #[must_use]
    pub fn channel_pitch(&self, channel: MidiChannel) -> Semitones {
        let (tuning, bend) = self.channel_parts(channel);
        tuning + bend
    }

    /// Returns the pitch note `id` sounds at, as a note number, or `None` if the note has ended or
    /// its number no longer keeps it.
    ///
    /// It is the note's own pitch plus its channel's (see [Pitch](crate#pitch)).
    ///
    /// # Examples
    ///
    /// A per-note bend moves one note, here all the way up by its range of 48 semitones:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_midi_receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = ChannelSettings::DEFAULT;
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(channel, on, 1, |_| None);
    /// let one = ChannelVoice::PerNotePitchBend { note: key, value: BendValue::MAX };
    /// receiver.receive(channel, one, 2, |_| None);
    /// assert_eq!(receiver.note_pitch(1).map(|pitch| pitch.key), Some(Semitones::new(60.0)));
    /// assert_eq!(receiver.note_pitch(1).map(|pitch| pitch.per_note_bend), Some(Semitones::new(48.0)));
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(108.0)));
    /// ```
    #[must_use]
    pub fn pitch(&self, id: Id) -> Option<Semitones> {
        self.note_pitch(id).map(NotePitch::sum)
    }

    /// Returns the four parts of the pitch of note `id`, or `None` as [`pitch`](Self::pitch)
    /// does.
    ///
    /// See the example on [`pitch`](Self::pitch).
    #[must_use]
    pub fn note_pitch(&self, id: Id) -> Option<NotePitch> {
        let (address, number) = self.locate(id)?;
        let (key, per_note_bend) = self.output.per_note.note_parts(address, number, id)?;
        let (channel_tuning, channel_bend) = self.channel_parts(address.channel);
        Some(NotePitch {
            key,
            per_note_bend,
            channel_tuning,
            channel_bend,
        })
    }

    /// Returns where a note of `key` on `channel` would sound if it started now, with no tuning
    /// of its key: for a sound that is no note, such as a release sample of a key. This receiver
    /// keeps no tuning of a key; where `tutti-universal-sysex`'s receiver is over it, its
    /// `pitch_of_key` has the scale's and the tuning program's in it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_units::Semitones;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let key = NoteNumber::new(60).unwrap();
    /// receiver.receive(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// let pitch = receiver.pitch_of_key(MidiChannel::MIN, key);
    /// assert_eq!(pitch.sum(), Semitones::new(62.0));
    /// ```
    #[must_use]
    pub fn pitch_of_key(&self, channel: MidiChannel, key: NoteNumber) -> NotePitch {
        let read = self.notes.voice_channel(channel).unwrap_or(channel);
        let (key, per_note_bend) = self.output.per_note.key_parts(Address::from(read), key);
        let (channel_tuning, channel_bend) = self.channel_parts(read);
        NotePitch {
            key,
            per_note_bend,
            channel_tuning,
            channel_bend,
        }
    }

    /// Returns the pressure of note `id`, as [`NoteControl::Pressure`] last gave it, or `None`
    /// for a note the receiver keeps nothing of. It is the note's Poly Pressure, and with a
    /// [Manager Channel](Self::set_manager) the larger of that and its two channels' Channel
    /// Pressure.
    #[must_use]
    pub fn note_pressure(&self, id: Id) -> Option<ControlValue> {
        let (address, number) = self.locate(id)?;
        let per_note = &self.output.per_note;
        let combined = per_note.note_combined(address, number, id);
        let own = per_note.value(address, number, PerNote::Pressure);
        Some(match combined {
            Some(combined) => combined.pressure,
            None => own.unwrap_or(ControlValue::MIN),
        })
    }

    /// Returns the pressures of note `id` apart, as a destination of Channel Pressure and one of
    /// Poly Pressure count them (CA-022), or `None` for a note the receiver keeps nothing of.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1, channel_voice::NoteNumber};
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue, Velocity};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let channel = MidiChannel::MIN;
    /// let key = NoteNumber::new(60).unwrap();
    /// receiver.receive(channel, ChannelVoice::note_on(key, Velocity::CENTER), 1, |_| None);
    /// receiver.receive(channel, ChannelVoice::ChannelPressure(ControlValue::MAX), 2, |_| None);
    ///
    /// let parts = receiver.note_pressure_parts(1).unwrap();
    /// assert_eq!(parts.channel, channel);
    /// assert_eq!(parts.channel_pressure, ControlValue::MAX);
    /// assert_eq!(parts.poly_pressure, ControlValue::MIN);
    /// ```
    #[must_use]
    pub fn note_pressure_parts(&self, id: Id) -> Option<NotePressureParts> {
        let (address, number) = self.locate(id)?;
        let per_note = &self.output.per_note;
        let (poly_pressure, managed) = per_note.note_pressures(address, number, id)?;
        let settings = &self.channels[address.channel.index()];
        let channel_pressure = managed.unwrap_or_else(|| settings.pressure_value());
        Some(NotePressureParts {
            channel: address.channel,
            channel_pressure,
            poly_pressure,
        })
    }

    /// Returns the Registered and Assignable Per-Note Controllers note `id` has: what it starts
    /// with besides its [`NoteStart`], which has its pitch and pressure. Call it at the start.
    ///
    /// Empty for a note that is not sounding, and for one a Per-Note Management detached.
    pub fn note_values(&self, id: Id) -> impl Iterator<Item = NoteControl> + '_ {
        let knob = RegisteredPerNoteController::SoundController5;
        let at = self.locate(id);
        // With a Manager Channel, the note's Control Change 74 is what its two channels give.
        let combined = at
            .and_then(|(address, number)| self.output.per_note.note_combined(address, number, id));
        let timbre = combined.map(|combined| NoteControl::Registered(knob, combined.timbre));
        let located =
            at.filter(|&(address, number)| !self.output.per_note.is_detached(address, number, id));
        let kept = located
            .into_iter()
            .flat_map(|(address, number)| self.output.per_note.values(address, number))
            .filter(|(which, _)| matches!(which, PerNote::Registered(_) | PerNote::Assignable(_)))
            .filter(move |&(which, _)| combined.is_none() || which != PerNote::Registered(knob))
            .filter_map(|(which, value)| which.note_control(value));
        timbre.into_iter().chain(kept)
    }

    /// Returns how much was lost: the notes [evicted](Losses::evicted) from a full set, the
    /// parameters and per-note values [refused](Losses::refused) for want of room, and the Data
    /// Entry messages of MIDI 1.0 input that were dropped.
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut losses = self.notes.losses();
        losses += self.output.per_note.losses();
        losses += self.translator.losses();
        losses += self.refused;
        losses
    }

    /// The Mode messages that move a successor's `channel`, in Mono when `was_mono`, to this
    /// one's mode.
    fn is_basic(&self, channel: MidiChannel) -> bool {
        match self.config.channel_notes.basic_channels {
            midi1::BasicChannels::Each { .. } => true,
            midi1::BasicChannels::One(one) => channel == one.channel,
        }
    }

    /// The address and Note Number of the note `id`, from the per-note state, which finds it
    /// however many there are. That has each note until its end, or until it is dropped for a
    /// newer note, of its number or, once it is let go, of another; `None` from then.
    fn locate(&self, id: Id) -> Option<(Address, NoteNumber)> {
        let (channel, number) = self.output.per_note.place_of(id)?;
        Some((Address::from(channel), number))
    }

    /// A Channel Mode message (Control Changes 120 to 127) on the Basic Channel `channel`.
    fn receive_mode_message(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: ControlValue,
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        self.channels[channel.index()].set_controller(controller, value);
        self.output.changes.controllers.insert(controller);
        self.output.changes.channels.insert(channel);
        // The one Channel Mode message whose value the channel keeps.
        if controller == ControllerNumber::LOCAL_CONTROL {
            self.mark_moved(channel, ChannelItem::Value(ChannelValue::LocalControl));
        }
        // Read before the message can move the mode.
        let omni = self.notes.is_omni_on(channel);
        let address = Address::from(channel);
        let reset = controller == ControllerNumber::RESET_ALL_CONTROLLERS;
        if reset && self.reset_lists[channel.index()] != ResetLists::NONE {
            if !omni {
                self.follow_pedals(channel, value, tuning);
            }
        } else {
            self.apply_notes(channel, tuning, |notes| {
                (
                    None,
                    notes.control_change(channel, controller, value.to_u7()),
                )
            });
        }
        // A mode is told also by a message for the one the channel is in. One it does not have,
        // Omni On with a Basic Channel for each Channel, is not written as the other.
        let mode = self.notes.mode_settings(channel);
        let told = match controller {
            ControllerNumber::OMNI_MODE_OFF => Some((ChannelValue::Omni, !mode.omni)),
            ControllerNumber::OMNI_MODE_ON => Some((ChannelValue::Omni, mode.omni)),
            ControllerNumber::MONO_MODE_ON => Some((ChannelValue::Mono, mode.mono.is_some())),
            ControllerNumber::POLY_MODE_ON => Some((ChannelValue::Mono, mode.mono.is_none())),
            _ => None,
        };
        if let Some((value, is_in_it)) = told {
            let stated = &mut self.stated[channel.index()];
            if is_in_it {
                stated.insert(ChannelItem::Value(value));
            } else {
                stated.remove(ChannelItem::Value(value));
            }
        }
        // A mode message that is only kept ends nothing.
        let kept = self.config.channel_notes.pedals_and_modes == midi1::PedalsAndModes::Keep;
        match controller.stop().filter(|_| !kept) {
            // Every sound of the channel is over, a tail's too.
            Some(Stop::Cut) => {
                self.output.per_note.end_channel(address);
                self.output.out.push(Event::SoundOff { channel });
            }
            // A key that All Notes Off lifted has had its Note Off, though a pedal keeps the
            // note.
            Some(Stop::Release) => {
                let notes = &self.notes;
                self.output.per_note.note_off_unless(address, |id| {
                    notes.keys_down(channel).any(|key| key.id == id)
                });
            }
            None => {}
        }
        if controller == ControllerNumber::RESET_ALL_CONTROLLERS && !omni {
            self.put_backs.count_one(PutBack::Controllers(channel));
            self.reset_values(channel, value);
        }
    }

    /// Brings the pedals and switches of the notes to what a Reset All Controllers of `value`
    /// makes of them under the channel's lists, the Damper Pedal first.
    fn follow_pedals(
        &mut self,
        channel: MidiChannel,
        value: ControlValue,
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        let mut after = self.channels[channel.index()];
        after.reset_by(
            &self.reset_lists[channel.index()],
            value,
            &self.starts[channel.index()],
        );
        for controller in SWITCH_CONTROLLERS {
            let to = after.controller(controller).to_u7();
            self.follow_pedal(channel, controller, to, tuning);
        }
    }

    /// Puts the pedal or switch `controller` of the notes where `to` has it, where that is
    /// another place than it is in.
    fn follow_pedal(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        to: U7,
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        let notes = &self.notes;
        let on = match controller {
            ControllerNumber::DAMPER_PEDAL => notes.is_damper_down(channel),
            ControllerNumber::PORTAMENTO_ON_OFF => notes.is_portamento_on(channel),
            ControllerNumber::SOSTENUTO => notes.is_sostenuto_down(channel),
            ControllerNumber::SOFT_PEDAL => notes.is_soft_down(channel),
            ControllerNumber::LEGATO_FOOTSWITCH => notes.is_legato_on(channel),
            _ => notes.is_hold_2_down(channel),
        };
        if to.is_on() != on {
            self.apply_notes(channel, tuning, |notes| {
                (None, notes.control_change(channel, controller, to))
            });
        }
    }

    /// The part of a Reset All Controllers of `value` that is the channel's state and not its
    /// notes'.
    fn reset_values(&mut self, channel: MidiChannel, value: ControlValue) {
        let lists = self.reset_lists[channel.index()];
        let pitch = self.channel_parts(channel);
        let before = self.channels[channel.index()];
        self.channels[channel.index()].reset_by(&lists, value, &self.starts[channel.index()]);
        self.config
            .leave_out_coarse_tuning(channel, &mut self.channels[channel.index()]);
        // RP-049 p.3: the 3D Sound Controllers go to their defaults, as anything no list names
        // does unless the lists keep it on this value. One that was told is written over, not
        // forgotten, so that a chase carries it. A list that names one has the last word.
        if lists.unnamed(value) != Rule::Listed(crate::Reset::Keep) {
            for parameter in three_dimensional_sound::Parameter::ALL {
                if let Some(parameter) = Parameter::registered(parameter.rpn())
                    && self.parameter(channel, parameter).is_some()
                    && let Some(default) = parameter.default_value()
                {
                    self.set_parameter(channel, parameter, default);
                }
            }
        }
        for (parameter, value) in lists.parameters(value) {
            self.set_parameter(channel, parameter, value);
        }
        let changes = &mut self.output.changes;
        changes.channels.insert(channel);
        self.channels[channel.index()].differences(&before, &mut changes.items);
        for controller in ChannelSettings::reset_names(&lists, value) {
            changes.controllers.insert(controller);
            if let Some(data) = DataController::new(controller) {
                if lists.controller(controller, value) != Rule::Listed(crate::Reset::Keep) {
                    self.stated[channel.index()].insert(ChannelItem::Controller(data));
                }
                changes.items.insert(ChannelItem::Controller(data));
            }
        }
        for kind in SettingKind::ALL {
            if matches!(lists.setting(kind, value), SettingRule::Set(_)) {
                changes.items.insert(kind.item());
            }
            // A message put it where it is, though it was there before.
            let resets = match lists.setting(kind, value) {
                SettingRule::Set(_) => true,
                SettingRule::Keep => false,
                SettingRule::Rp015 => {
                    matches!(kind, SettingKind::ChannelPressure | SettingKind::PitchBend)
                }
            };
            if resets {
                self.stated[channel.index()].insert(kind.item());
            }
        }
        self.report_if_moved(channel, pitch);
        if lists.setting(SettingKind::ChannelPressure, value) != SettingRule::Keep {
            self.output
                .push_per_note(|state| state.reset_pressure(Address::from(channel)));
        }
    }

    /// Ends the note of `key` on `channel`, whose events are `read`'s.
    fn end_note(
        &mut self,
        channel: MidiChannel,
        read: MidiChannel,
        key: NoteNumber,
        data: NoteData,
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        self.apply_notes(read, tuning, |notes| {
            let received = notes.note_off(channel, key, data, choose);
            (received.note, received.events)
        })
    }

    /// A Channel Voice message on `channel` that is read as `read`'s.
    fn receive_voice(
        &mut self,
        channel: MidiChannel,
        read: MidiChannel,
        message: ChannelVoice,
        id: Id,
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        let address = Address::from(read);
        let index = read.index();
        match message {
            ChannelVoice::NoteOn {
                note,
                velocity,
                attribute,
            } => {
                let data = NoteData {
                    velocity,
                    attribute,
                };
                let mut taken = None;
                self.apply_notes(read, tuning, |notes| {
                    let received = notes.note_on(channel, note, data, id);
                    taken = received.note;
                    (None, received.events)
                });
                return taken;
            }
            ChannelVoice::NoteOff {
                note,
                velocity,
                attribute,
            } => {
                let data = NoteData {
                    velocity,
                    attribute,
                };
                return self.end_note(channel, read, note, data, tuning, choose);
            }
            ChannelVoice::ControlChange { controller, value } => {
                self.apply_notes(read, tuning, |notes| {
                    (
                        None,
                        notes.control_change(channel, controller, value.to_u7()),
                    )
                });
                self.set_controller(read, controller, value);
            }
            ChannelVoice::ChannelPressure(value) => {
                let pitch = self.channel_parts(read);
                self.channels[index].set_pressure(Normalized::round_from(value));
                self.mark_moved(read, ChannelItem::Value(ChannelValue::Pressure));
                self.report_if_moved(read, pitch);
            }
            ChannelVoice::PitchBend(value) => {
                let pitch = self.channel_parts(read);
                self.channels[index].set_pitch_bend(Bipolar::round_from(value));
                self.mark_moved(read, ChannelItem::Value(ChannelValue::PitchBend));
                self.report_if_moved(read, pitch);
            }
            // RPN 00/07 is the per-note state's.
            ChannelVoice::RegisteredController { controller, .. }
            | ChannelVoice::RelativeRegisteredController { controller, .. }
                if controller == Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND =>
            {
                self.output
                    .push_per_note(|state| state.receive(address, message));
                let range = self.output.per_note.sensitivities()[index];
                self.channels[index].set_per_note_pitch_bend_sensitivity(range);
                self.mark_moved(
                    read,
                    ChannelItem::Value(ChannelValue::PerNotePitchBendSensitivity),
                );
            }
            ChannelVoice::RegisteredController { controller, value } => {
                self.set_registered_value(read, controller, value);
            }
            ChannelVoice::RelativeRegisteredController { controller, data } => {
                // A parameter kept by number steps from 0 until it has a value.
                let value = match Parameter::try_from(controller).ok() {
                    Some(parameter) => Some(self.relative_parameter(read, parameter, data)),
                    None => self.channels[index].relative_value(controller, data),
                };
                if let Some(value) = value {
                    self.set_registered_value(read, controller, value);
                }
            }
            ChannelVoice::RegisteredPerNoteController { .. }
            | ChannelVoice::AssignablePerNoteController { .. }
            | ChannelVoice::PerNotePitchBend { .. }
            | ChannelVoice::PolyPressure { .. }
            | ChannelVoice::PerNoteManagement { .. } => {
                if let ChannelVoice::PerNoteManagement { note, management } = message
                    && management.resets()
                {
                    self.notes_reset[index].insert(note);
                    if let Some(channel) = MidiChannel::all().nth(index) {
                        self.put_backs.count_one(PutBack::Notes(channel));
                    }
                }
                self.output
                    .push_per_note(|state| state.receive(address, message));
            }
            // The state keeps SoundFont's; the others have no function of their own here.
            ChannelVoice::AssignableController { controller, value } => {
                self.set_assignable_value(read, controller, value);
            }
            ChannelVoice::RelativeAssignableController { controller, data } => {
                let value = match Parameter::try_from(controller).ok() {
                    Some(parameter) => Some(self.relative_parameter(read, parameter, data)),
                    None => self.channels[index].relative_assignable(controller, data),
                };
                if let Some(value) = value {
                    self.set_assignable_value(read, controller, value);
                }
            }
            ChannelVoice::ProgramChange { program, bank } => {
                self.channels[index].set_program(program, bank);
                self.mark_moved(read, ChannelItem::Value(ChannelValue::Program));
            }
        }
        None
    }

    /// Registered Controller `rpn` of `channel` took `value`.
    fn set_registered_value(&mut self, channel: MidiChannel, rpn: Rpn, value: ControlValue) {
        if let Ok(parameter) = Parameter::try_from(rpn) {
            self.set_parameter(channel, parameter, value);
            return;
        }
        if rpn == Rpn::CHANNEL_COARSE_TUNING
            && !self.config.coarse_tuning_channels.contains(channel)
        {
            return;
        }
        let data = DataEntry::from(value);
        let before = self.channel_parts(channel);
        let state = &mut self.channels[channel.index()];
        let channel_value = match rpn {
            // The number is the top 7 bits (section 7.4.7.1).
            Rpn::TUNING_PROGRAM_SELECT => {
                state.set_tuning_program(data.msb());
                ChannelValue::TuningProgram
            }
            Rpn::TUNING_BANK_SELECT => {
                state.set_tuning_bank(data.msb());
                ChannelValue::TuningBank
            }
            _ => {
                let Some(changed) = state.set_registered(rpn, data) else {
                    return;
                };
                if changed == Changed::Pitch {
                    self.report_if_moved(channel, before);
                }
                match rpn {
                    Rpn::PITCH_BEND_SENSITIVITY => ChannelValue::PitchBendSensitivity,
                    Rpn::CHANNEL_FINE_TUNING => ChannelValue::FineTuning,
                    Rpn::CHANNEL_COARSE_TUNING => ChannelValue::CoarseTuning,
                    _ => ChannelValue::ModulationDepthRange,
                }
            }
        };
        self.mark_moved(channel, ChannelItem::Value(channel_value));
    }

    /// The value a relative change of `delta` gives `parameter`.
    fn relative_parameter(
        &self,
        channel: MidiChannel,
        parameter: Parameter,
        delta: i32,
    ) -> ControlValue {
        self.parameter(channel, parameter)
            .unwrap_or(ControlValue::MIN)
            .saturating_add_signed(delta)
    }

    /// A message told `channel` the value of `parameter`; a new one is refused and counted when
    /// the room is full.
    fn set_parameter(&mut self, channel: MidiChannel, parameter: Parameter, value: ControlValue) {
        let (owner, id) = parameter.place(channel.index());
        if self.parameters.insert(owner, id, value) {
            self.output.changes.parameters.insert(channel);
            self.output.changes.channels.insert(channel);
        } else {
            self.refused += Losses::lost(1);
        }
    }

    /// Records that a message told `channel` its `item`.
    fn mark_moved(&mut self, channel: MidiChannel, item: ChannelItem) {
        self.moved[channel.index()].insert(item);
        self.stated[channel.index()].insert(item);
        self.output.changes.items.insert(item);
        self.output.changes.channels.insert(channel);
    }

    fn set_controller(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: ControlValue,
    ) {
        self.output.changes.controllers.insert(controller);
        self.output.changes.channels.insert(channel);
        let index = channel.index();
        let data = DataController::new(controller);
        // An LSB is part of the value of its MSB, so it can change that item too. No other item
        // changes with one controller.
        let msb = data.and_then(DataController::paired_msb);
        let before = msb.map(|msb| self.channels[index].pair_of(msb));
        self.channels[index].set_controller(controller, value);
        let Some(data) = data else {
            return;
        };
        self.mark_moved(channel, ChannelItem::Controller(data));
        if let Some(msb) = msb
            && before != Some(self.channels[index].pair_of(msb))
        {
            self.mark_moved(channel, ChannelItem::Controller(msb));
        }
    }

    fn set_assignable_value(&mut self, channel: MidiChannel, nrpn: Nrpn, value: ControlValue) {
        if let Ok(parameter) = Parameter::try_from(nrpn) {
            self.set_parameter(channel, parameter, value);
            return;
        }
        let index = channel.index();
        self.channels[index].set_assignable(nrpn, value);
        if nrpn.bank() == soundfont_nrpn::BANK
            && let Some(generator) = Generator::new(nrpn.index().get())
        {
            self.mark_moved(channel, ChannelItem::Generator(generator));
        }
    }

    /// Marks what of the mode a message changed: it is kept by the notes.
    fn mark_mode_moved(&mut self, channel: MidiChannel, before: ModeSettings) {
        let after = self.notes.mode_settings(channel);
        for (channel_value, changed) in [
            (ChannelValue::Omni, after.omni != before.omni),
            (ChannelValue::Mono, after.mono != before.mono),
            (
                ChannelValue::PortamentoSource,
                after.source != before.source,
            ),
        ] {
            if changed {
                self.mark_moved(channel, ChannelItem::Value(channel_value));
            }
        }
    }

    /// Gives the per-note state the range `channel`'s settings have.
    fn send_per_note_sensitivity(&mut self, channel: MidiChannel) {
        let range = self.channels[channel.index()].per_note_pitch_bend_sensitivity();
        if self.output.per_note.sensitivities()[channel.index()] != range {
            let message = ChannelVoice::RegisteredController {
                controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                value: sensitivity_data(range),
            };
            self.output
                .push_per_note(|state| state.receive(Address::from(channel), message));
        }
    }

    /// Has the note rules read a message, by `call`, and reports their events on `read`.
    /// `call` also names a note that its message ended, which lets go of its key before the
    /// events: a key that returns is started anew.
    fn apply_notes(
        &mut self,
        read: MidiChannel,
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
        call: impl for<'a> FnOnce(
            &'a mut midi1::Receiver<Id, NoteData>,
        ) -> (Option<Id>, &'a [midi1::Event<Id, NoteData>]),
    ) -> Option<Id> {
        let from = self.output.out.len();
        let (ended, events) = call(&mut self.notes);
        if let Some(ended) = ended {
            self.output.per_note.note_off(Address::from(read), ended);
        }
        self.output.push_notes(read, events, tuning);
        // The channel's parts are worked out only where a start says them: most messages
        // start no note.
        for index in from..self.output.out.len() {
            if !matches!(
                self.output.out[index],
                Event::Note(
                    midi1::Event::Start(_)
                        | midi1::Event::Retarget { .. }
                        | midi1::Event::Retrigger { .. }
                )
            ) {
                continue;
            }
            let (channel_tuning, channel_bend) = self.channel_parts(read);
            if let Event::Note(
                midi1::Event::Start(note)
                | midi1::Event::Retarget { to: note, .. }
                | midi1::Event::Retrigger { to: note, .. },
            ) = &mut self.output.out[index]
            {
                note.data.pitch.channel_tuning = channel_tuning;
                note.data.pitch.channel_bend = channel_bend;
            }
        }
        ended
    }

    fn sound_off_every_channel(&mut self) {
        let every = MidiChannel::all().map(|channel| Event::SoundOff { channel });
        self.output.out.extend(every);
    }

    /// Reports the pitch of `channel` if it is not `before`, its [parts](Self::channel_parts)
    /// before the call changed anything.
    fn report_if_moved(&mut self, channel: MidiChannel, before: (Semitones, Semitones)) {
        if self.channel_parts(channel) != before {
            self.report_channel_pitch(channel);
        }
    }

    fn report_channel_pitch(&mut self, channel: MidiChannel) {
        let (channel_tuning, channel_bend) = self.channel_parts(channel);
        self.output.out.push(Event::ChannelPitch {
            channel,
            channel_tuning,
            channel_bend,
        });
    }

    /// [`NotePitch::channel_tuning`] and [`NotePitch::channel_bend`] of `channel`.
    fn channel_parts(&self, channel: MidiChannel) -> (Semitones, Semitones) {
        let index = channel.index();
        let settings = &self.channels[index];
        let tuning =
            settings.channel_tuning() + self.pitch_control[index] + self.master_tuning(channel);
        // With a Manager Channel, the rest is each note's own.
        if self.output.per_note.managers().manager(index).is_some() {
            return (tuning, Semitones::new(0.0));
        }
        let pressure = self.pressure_at_full[index] * settings.pressure().get();
        let timbre = self.routed_timbre[index].map_or(Semitones::new(0.0), |timbre| {
            timbre.pitch_at_full * Normalized::round_from(timbre.position).get()
        });
        let bend = settings.pitch_bend_sensitivity() * settings.pitch_bend().get();
        (tuning + pressure + timbre, bend)
    }

    /// What `channel` gives its notes and, as a Manager Channel, its Member Channels' notes.
    fn reading(&self, channel: MidiChannel) -> ChannelReading {
        let index = channel.index();
        let settings = &self.channels[index];
        let timbre = self.routed_timbre[index];
        ChannelReading {
            values: ChannelValues {
                bend: settings.pitch_bend_sensitivity() * settings.pitch_bend().get(),
                pressure: settings.pressure_value(),
                // Once routed, a controller controls only what its routing says (General MIDI
                // 2 section 4.6.2), and what nothing controls is at its start. The clause
                // names no value: the start is this receiver's reading of it.
                timbre: match timbre {
                    Some(_) => &self.starts[index],
                    None => settings,
                }
                .controller(ControllerNumber::SOUND_CONTROLLER_5),
                position: timbre.map(|timbre| timbre.position),
            },
            pressure_at_full: self.pressure_at_full[index],
            timbre_at_full: timbre.map_or(Semitones::new(0.0), |timbre| timbre.pitch_at_full),
        }
    }

    fn readings(&self) -> [ChannelReading; 16] {
        let mut readings = [ChannelReading::NEUTRAL; 16];
        for channel in MidiChannel::all() {
            readings[channel.index()] = self.reading(channel);
        }
        readings
    }

    /// Tells the notes of channels with a Manager Channel what has moved with `channel`. Every
    /// call that can change what a channel reads ends with this or [`follow_every_channel`].
    ///
    /// [`follow_every_channel`]: Self::follow_every_channel
    #[inline]
    fn follow_channel(&mut self, channel: MidiChannel) {
        if self.output.per_note.managers().any() {
            self.follow_managed_channel(channel);
        }
    }

    // Out of line, so that a receiver without Manager Channels pays the test alone.
    #[inline(never)]
    fn follow_managed_channel(&mut self, channel: MidiChannel) {
        let mut readings = self.output.per_note.managers().readings();
        readings[channel.index()] = self.reading(channel);
        self.follow(readings);
    }

    fn follow_every_channel(&mut self) {
        if self.output.per_note.managers().any() {
            self.follow(self.readings());
        }
    }

    fn follow(&mut self, readings: [ChannelReading; 16]) {
        let out = &mut self.output.out;
        self.output
            .per_note
            .follow_channels(readings, |event| out.push(Event::PerNote(event)));
    }
}

#[cfg(test)]
mod tests;
