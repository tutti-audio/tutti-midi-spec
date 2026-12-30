//! The one writer of what a target lacks.
//!
//! It goes through fixed places, in the order a target is to get the messages. A place is read
//! from two ends, the one that is wanted and the one the target has, so that a chase, a return to
//! the start and the chases that are paced are one walk.

use core::cell::OnceCell;
use core::ops::{ControlFlow, Range};

use tutti_midi_set::Set;
use tutti_midi1::MidiChannel;
use tutti_midi1::U7;
use tutti_midi1::channel_mode::NumberOfChannels;
use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::{ControllerNumber, SWITCH_CONTROLLERS};
use tutti_midi1::receiver::ModeSettings;
use tutti_midi1::receiver::PedalsAndModes;
use tutti_ump::midi2::{Bank, BendValue, ChannelVoice, ControlValue, PerNoteManagement};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::translation::ParameterSelection;
use tutti_ump::{Address, Group, Message, Ump};

use super::wire::Wire;
use super::{CapacityMismatch, Checkpoint, Receiver};
use crate::items::{ChannelItem, ChannelValue, DataController, ItemSet, LAST_RANK};
use crate::parameter::Parameter;
use crate::per_note::PerNote;
use crate::pool::ValuePool;
use crate::put_backs::{PutBack, PutBacks};
use crate::settings::{Channel, ChannelSettings};

/// The Note Numbers.
const KEYS: u32 = 128;

/// The places of one channel: the two modes, the items by rank, the switches, the parameters of
/// its two owners and the values of its Note Numbers.
const ITEMS: u32 = 2;
/// Each rank of items has a place for each bit of an [`ItemSet`].
const RANK: u32 = 256;
const SWITCHES: u32 = ITEMS + 9 * RANK;
const _: () = assert!(LAST_RANK == 8);
const PARAMETERS: u32 = SWITCHES + 8;
const OWNER: u32 = 65_536;
const NOTES: u32 = PARAMETERS + 2 * OWNER;
const NOTE: u32 = 1024;
/// The parameter selection, after all that selects one.
const SELECTION: u32 = NOTES + KEYS * NOTE;
/// The kind of number that came last, which Data Entry belongs to.
const LAST_SELECTION: u32 = SELECTION + 1;
/// The Data Entry LSB the next MSB takes, after the selection it belongs to.
const DATA_LSB: u32 = LAST_SELECTION + 1;
/// The bank that waits for a Program Change, after all that sends one.
const BANK: u32 = DATA_LSB + 1;
const CHANNEL: u32 = BANK + 1;

/// The Per-Note Managements of every channel come before all else: the values one frees make the
/// room of another's.
const CHANNELS: u32 = 16 * KEYS;

/// Past the last place: the walk is over.
const END: u32 = CHANNELS + 16 * CHANNEL;

/// How far a paced chase has come: [`Receiver::chase_paced`] and
/// [`Receiver::chase_to_start_paced`] go on from it.
///
/// Start with [`new`](Self::new) and the protocol the target reads, or with the default, which
/// is MIDI 2.0. After anything but the chase's own calls changed the source or the record,
/// start over: what was sent is in the record, so nothing is sent twice.
///
/// Before you drop a cursor, [finish its message](Receiver::finish_message). A message that is
/// several on MIDI 1.0 is in the record once its last one is taken, so a chase that starts
/// over after half of it does not know the target has that half.
///
/// # Examples
///
/// See the example on [`Receiver::chase_paced`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChaseCursor {
    place: u32,
    group: Option<Group>,
    protocol: Protocol,
    /// The message some of whose packets are out, and how many.
    current: Option<(MidiChannel, Wire)>,
    part: u8,
    /// The second of two messages of one place, not yet started.
    pending: Option<(MidiChannel, Wire)>,
    /// The put-back being sent, and the message or note of it that comes next.
    putting: Option<(PutBack, u8)>,
    /// What the record holds once the message out is all of it.
    mark: Option<(PutBack, u32)>,
}

impl ChaseCursor {
    /// Creates a cursor at the start of a chase for a target that reads `protocol`.
    ///
    /// On MIDI 1.0 the messages are MIDI 1.0 ones (M2-115 translation), a value has the 7 or 14
    /// bits they carry, and what has no MIDI 1.0 form is left out: per-note pitch bend, per-note
    /// controllers and Per-Note Management. The parameter selection of each channel ends as the
    /// source's is, or with the Null Function. The record of a MIDI 1.0 target takes each
    /// message you send it through [`Checkpoint::translate`](crate::Checkpoint::translate)
    /// first.
    ///
    /// The target ends on the source's program and bank, and on MIDI 1.0 its next Program Change
    /// picks from the bank the source's does. A channel that was named no program, or no bank,
    /// is on the one it starts with: that of [`Config`](crate::Config)'s start program, or else
    /// program 0 of bank 0/0. The chase writes it where the target was told another.
    ///
    /// A target that was never told a program is written none, so an instrument whose preset
    /// your app picked keeps it until the source names a program. From then on a chase brings
    /// back the start program, not your preset: name the preset's program in
    /// `Config`'s start with
    /// [`ChannelSettings::with_program`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChaseCursor;
    /// use tutti_ump::stream::Protocol;
    ///
    /// let cursor = ChaseCursor::new(Protocol::Midi1);
    /// assert_ne!(cursor, ChaseCursor::default());
    /// ```
    #[must_use]
    pub const fn new(protocol: Protocol) -> Self {
        Self {
            place: 0,
            group: None,
            protocol,
            current: None,
            part: 0,
            pending: None,
            putting: None,
            mark: None,
        }
    }
}

impl ChaseCursor {
    /// Returns this cursor writing its packets on `group`, for a target that listens on another
    /// Group than this receiver. The record then reads by that Group too.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChaseCursor;
    /// use tutti_ump::Group;
    ///
    /// let cursor = ChaseCursor::default();
    /// assert_ne!(cursor.with_group(Group::MIN), cursor);
    /// ```
    #[must_use]
    pub const fn with_group(mut self, group: Group) -> Self {
        self.group = Some(group);
        self
    }
}

/// The two Control Changes of a Bank Select.
const BANK_SELECTS: [ControllerNumber; 2] = [
    ControllerNumber::BANK_SELECT,
    ControllerNumber::BANK_SELECT_LSB,
];

/// What a chase's target was told: what [`Receiver::chase_paced`] reads and keeps.
///
/// A [`Checkpoint`] is one. A layer that keeps more state than a [`Receiver`] implements it for
/// its own record, so that the channel voice walk runs against it.
///
/// # Examples
///
/// See the example on [`Receiver::chase_paced`].
pub trait ChaseRecord {
    /// Returns what the target has of the channels.
    fn channel_voice(&self) -> &Receiver<u8>;

    /// Makes the record read MIDI 1.0 as `group`'s, with what it has read so far.
    fn set_group(&mut self, group: Group);

    /// Reads a MIDI 1.0 message as the target does, as [`Checkpoint::translate`] does.
    fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice>;

    /// Takes a message sent to the target, as [`Checkpoint::record_sent`] does.
    fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice);

    /// Takes what [`Receiver::put_backs`] of this record is to return from now on: the walk
    /// says so what the target has had of what put values back.
    fn record_put_backs(&mut self, put_backs: PutBacks);

    /// Whether the walk skips `message` on `channel`, written as `protocol`: the target
    /// would take it for something else, or not at all.
    fn skips(&self, _channel: MidiChannel, _message: &ChannelVoice, _protocol: Protocol) -> bool {
        false
    }
    /// Whether the walk skips all of `channel`, for a target that is to be sent nothing of it.
    /// Nothing of it is recorded, so a walk that no longer skips the channel writes it.
    fn skips_channel(&self, _channel: MidiChannel) -> bool {
        false
    }
}

impl ChaseRecord for Checkpoint {
    fn channel_voice(&self) -> &Receiver<u8> {
        &self.record
    }

    fn set_group(&mut self, group: Group) {
        self.record.set_group(group);
    }

    fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        Checkpoint::translate(self, channel, message)
    }

    fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        Checkpoint::record_sent(self, channel, message);
    }

    fn record_put_backs(&mut self, put_backs: PutBacks) {
        self.record.set_put_backs(put_backs);
    }
}

impl Default for ChaseCursor {
    fn default() -> Self {
        Self::new(Protocol::Midi2)
    }
}

/// The first pedal or switch from place `from` on that the target of `record` has down or on,
/// lifted.
fn next_down(record: &Receiver<u8>, from: u32) -> Option<Found> {
    let places = MidiChannel::all().flat_map(|channel| {
        let switches = SWITCH_CONTROLLERS.into_iter().enumerate();
        switches.map(move |switch| (channel, switch))
    });
    (0..).zip(places).skip_while(|&(at, _)| at < from).find_map(
        |(at, (channel, (index, controller)))| {
            let value = record.channels[channel.index()].controller(controller);
            (record.switches(channel)[index] || value.is_on()).then(|| Found {
                next: at + 1,
                channel,
                message: Wire::Voice(ChannelVoice::control_change(controller, ControlValue::MIN)),
                then: None,
            })
        },
    )
}

/// What one end of a chase has of a channel.
struct View<'a> {
    settings: &'a ChannelSettings,
    mode: ModeSettings,
    /// Whether the note rules have each of [`SWITCH_CONTROLLERS`] down.
    down: [bool; 6],
    /// The items the channel was told, also at the value it starts with.
    told: ItemSet,
    /// What MIDI 1.0 input has selected, or said half of.
    selection: ParameterSelection,
    /// The Data Entry LSB the next MSB takes, where it takes one that came by MIDI 1.0.
    data_lsb: Option<U7>,
    /// Whether a Data Entry LSB sent now changes no value.
    takes_data_lsb: bool,
    /// The bank MIDI 1.0 input has for the next Program Change.
    waiting: Option<Bank>,
    /// What the channel starts with.
    start: &'a ChannelSettings,
}

/// An end of a chase.
enum End<'a, Id> {
    /// What a receiver keeps.
    Of(&'a Receiver<Id>),
    /// Channels at their `starts`, in the Modes given.
    Start {
        starts: &'a [ChannelSettings; 16],
        modes: &'a dyn Fn(MidiChannel) -> ModeSettings,
    },
}

impl<Id: Copy + Eq + core::hash::Hash> End<'_, Id> {
    /// The parameters and the per-note values, where it has any.
    fn pools(&self) -> Option<(&ValuePool, &ValuePool)> {
        match *self {
            End::Of(receiver) => Some((&receiver.parameters, receiver.output.per_note.stored())),
            End::Start { .. } => None,
        }
    }

    fn is_start_unknown(&self) -> bool {
        matches!(self, End::Of(receiver) if receiver.is_start_unknown)
    }

    fn view(&self, channel: MidiChannel) -> View<'_> {
        match *self {
            End::Of(receiver) => {
                // Every field is named, so that one a chase is to write does not compile until
                // it is read here, or said here to be none of a chase's.
                let Receiver {
                    group,
                    // The caller's, as the reset lists below.
                    config: _,
                    // Its modes, switches and selections are read through it below.
                    notes,
                    channels,
                    starts,
                    own_starts: _,
                    // What a note starts with, not what was said.
                    moved: _,
                    stated,
                    // Chased ahead of the walk.
                    put_backs: _,
                    notes_reset: _,
                    start_modes: _,
                    // What a layer above sets, and chases by its own messages.
                    master_tuning: _,
                    master_tuned: _,
                    pitch_control: _,
                    pressure_at_full: _,
                    routed_timbre: _,
                    translator,
                    // The generators are items of the settings.
                    soundfont: _,
                    reset_lists: _,
                    // Read by `pools`, with the values of the notes.
                    parameters: _,
                    // Read by `is_start_unknown`.
                    is_start_unknown: _,
                    refused: _,
                    // Where the sequence stands, which the player sends itself.
                    system: _,
                    output: _,
                } = receiver;
                let index = channel.index();
                View {
                    selection: receiver.selection(channel),
                    data_lsb: receiver.next_data_lsb(channel),
                    takes_data_lsb: receiver.takes_data_lsb(channel),
                    waiting: translator.bank(Address {
                        group: *group,
                        channel,
                    }),
                    start: &starts[index],
                    settings: &channels[index],
                    told: stated[index],
                    mode: notes.mode_settings(channel),
                    down: receiver.switches(channel),
                }
            }
            End::Start { starts, modes } => View {
                settings: &starts[channel.index()],
                mode: modes(channel),
                down: [false; 6],
                told: ItemSet::EMPTY,
                selection: ParameterSelection::NONE,
                data_lsb: None,
                takes_data_lsb: false,
                waiting: None,
                start: &starts[channel.index()],
            },
        }
    }
}

/// One step of the walk.
struct Found {
    /// Where the walk goes on.
    next: u32,
    channel: MidiChannel,
    message: Wire,
    /// A second message of the same place.
    then: Option<Wire>,
}

/// Hands to `visit`, in their order, the message of each place from `from` on where `target`
/// lacks what `source` has, until it breaks. `basic` says which channels take Mode messages.
///
/// On MIDI 1.0 the places of what it cannot carry are passed, and each channel ends with its
/// parameter selection.
///
/// A visitor that does not break is given a target that stays as it was.
fn walk<S: Copy + Eq + core::hash::Hash, T: Copy + Eq + core::hash::Hash>(
    source: &End<'_, S>,
    target: &End<'_, T>,
    basic: &dyn Fn(MidiChannel) -> bool,
    protocol: Protocol,
    from: u32,
    alike: Set<MidiChannel>,
    // Whether `target` takes what the walk writes before the walk goes on, as the record of a
    // paced chase does: a message the record skips never reaches it.
    taken: bool,
    visit: &mut dyn FnMut(Found) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let midi1 = protocol == Protocol::Midi1;
    let mut wire = |next, channel, [first, second]: [Option<Wire>; 2]| match first {
        Some(message) => visit(Found {
            next,
            channel,
            message,
            then: second,
        }),
        None => ControlFlow::Continue(()),
    };
    let wanted_pools = source.pools();
    let kept_pools = target.pools();
    let is_unknown_start = target.is_start_unknown();
    // What puts values back goes ahead of them: the Per-Note Management of the notes.
    let has_values = kept_pools.is_some_and(|(_, kept)| !kept.is_empty());
    if !midi1 && from < CHANNELS && has_values {
        for channel in MidiChannel::all().skip((from / KEYS) as usize) {
            let kept = kept_pools.map(|(_, kept)| kept);
            let Some(kept) = kept.filter(|kept| !kept.is_empty_in(notes_of(channel))) else {
                continue;
            };
            for (key, number) in (0..).zip((0..).map_while(NoteNumber::new)) {
                let at = u32::from(channel.get()) * KEYS + key;
                if at < from {
                    continue;
                }
                let owner = at as usize;
                let lacks =
                    |id| wanted_pools.is_none_or(|(_, values)| values.get(owner, id).is_none());
                if kept.iter(owner).any(|(id, _)| lacks(id)) {
                    let reset = PerNoteManagement::Reset.voice(number);
                    wire(at + 1, channel, [Some(Wire::Voice(reset)), None])?;
                }
            }
        }
    }
    let from = from.max(CHANNELS) - CHANNELS;
    for channel in MidiChannel::all().skip((from / CHANNEL) as usize) {
        let base = u32::from(channel.get()) * CHANNEL;
        let at = from.saturating_sub(base);
        let place = |slot: u32| CHANNELS + base + slot;
        let (source, target) = (source.view(channel), target.view(channel));
        // What the source was told and the target never was, at whatever value.
        let untold = if is_unknown_start {
            source.told.difference(target.told)
        } else {
            ItemSet::EMPTY
        };
        // Worked out where the walk asks, which for most places it does not: the bank an end's
        // next Program Change picks from, where a Bank Select that waits says another than the
        // one the channel is on, and the Program Change the target lacks.
        let bank = |view: &View<'_>| view.settings.bank_or(view.start.start_bank());
        let waits = |view: &View<'_>| view.waiting.unwrap_or_else(|| bank(view));
        let program_change = || {
            let had = bank(&target);
            let waiting = if midi1 { waits(&target) } else { had };
            source.settings.program_change(
                target.settings,
                source.start,
                had,
                waiting,
                is_unknown_start,
                untold.contains(ChannelItem::Value(ChannelValue::Program)),
            )
        };
        // What a write may have moved from the start both ends descend from. Where neither
        // end was written and nothing else of the channel differs, there is nothing to
        // compare.
        let unwritten = source.settings.unwritten_with(target.settings);
        let [registered, assignable] = Parameter::owners(channel.index());
        let owners = registered..assignable + 1;
        // A target's parameter may have a default to go back to, so it counts too.
        let no_values = wanted_pools.is_none_or(|(parameters, values)| {
            values.is_empty_in(notes_of(channel)) && parameters.is_empty_in(owners.clone())
        }) && kept_pools
            .is_none_or(|(parameters, _)| parameters.is_empty_in(owners));
        // A Bank Select that waits for its Program Change was said, at whatever bank.
        let unsaid_bank = is_unknown_start && source.waiting.is_some() && target.waiting.is_none();
        let skip = alike.contains(channel);
        if skip
            && unwritten
            && no_values
            && untold.is_empty()
            && source.mode == target.mode
            && source.down == target.down
            && !(midi1 && unsaid_bank)
            && (!midi1
                || (source.selection, source.data_lsb, waits(&source))
                    == (target.selection, target.data_lsb, waits(&target)))
        {
            continue;
        }
        // The message of a Mode or of the glide source, which a channel as a whole has.
        let of_mode = |value| {
            let wanted = Channel {
                settings: *source.settings,
                mode: source.mode,
            };
            wanted.message(ChannelItem::Value(value))
        };
        if basic(channel) {
            let modes = [
                (source.mode.omni != target.mode.omni, ChannelValue::Omni),
                (source.mode.mono != target.mode.mono, ChannelValue::Mono),
            ]
            .map(|(differs, value)| (differs || untold.contains(ChannelItem::Value(value)), value));
            for (slot, (differs, value)) in (0..).zip(modes) {
                if at <= slot
                    && differs
                    && let Some(message) = of_mode(value)
                {
                    wire(place(slot + 1), channel, voices([Some(message), None]))?;
                }
            }
        }
        if at < SWITCHES {
            let mut items = ItemSet::EMPTY;
            if !skip || source.settings.mostly_written_with(target.settings) {
                source.settings.differences(target.settings, &mut items);
            } else if !unwritten {
                let of = source.settings.written_with(target.settings);
                source
                    .settings
                    .differences_of(target.settings, of, &mut items);
            }
            items |= untold;
            for of_mode in [
                ChannelValue::Omni,
                ChannelValue::Mono,
                ChannelValue::PortamentoSource,
            ] {
                items.remove(ChannelItem::Value(of_mode));
            }
            // By the bank it plays, not by whether a message named it.
            let program = ChannelItem::Value(ChannelValue::Program);
            let program_at = ITEMS
                + u32::from(program.rank()) * RANK
                + u32::try_from(program.bit()).unwrap_or(RANK);
            let change = if at <= program_at {
                program_change()
            } else {
                None
            };
            if change.is_some() {
                items.insert(program);
            } else {
                items.remove(program);
            }
            // The pedals and switches go by the position the notes have them in, last.
            for controller in SWITCH_CONTROLLERS {
                if let Some(controller) = DataController::new(controller) {
                    items.remove(ChannelItem::Controller(controller));
                }
            }
            let glides = source.mode.source.is_some() && source.mode.source != target.mode.source;
            let ranks = if glides || items != ItemSet::EMPTY {
                LAST_RANK
            } else {
                0
            };
            for rank in 1..=ranks {
                let rank_at = ITEMS + u32::from(rank) * RANK;
                if at >= rank_at + RANK {
                    continue;
                }
                // The glide source is no setting: it has the place of its rank to itself.
                let glide = ChannelItem::Value(ChannelValue::PortamentoSource);
                if rank == glide.rank() {
                    if at <= rank_at
                        && source.mode.source.is_some()
                        && source.mode.source != target.mode.source
                        && let Some(message) = of_mode(ChannelValue::PortamentoSource)
                    {
                        wire(place(rank_at + 1), channel, voices([Some(message), None]))?;
                    }
                    continue;
                }
                for item in items.iter().filter(|item| item.rank() == rank) {
                    let slot = rank_at + u32::try_from(item.bit()).unwrap_or(RANK);
                    if slot >= at {
                        let messages = if item == program {
                            [change, None]
                        } else {
                            source.settings.messages_of(items, item)
                        };
                        wire(place(slot + 1), channel, voices(messages))?;
                    }
                }
            }
        }
        for (slot, (index, controller)) in
            (SWITCHES..).zip(SWITCH_CONTROLLERS.into_iter().enumerate())
        {
            if slot < at {
                continue;
            }
            let (down, had) = (source.down[index], target.down[index]);
            let current = source.settings.controller(controller);
            let value = match (down, current.is_on()) {
                (true, false) => ControlValue::MAX,
                (false, true) if had => ControlValue::MIN,
                (false, true) => continue,
                _ => current,
            };
            if down != had
                || target.settings.controller(controller) != value
                || source.settings.newly_received(target.settings, controller)
            {
                let message = ChannelVoice::control_change(controller, value);
                wire(place(slot + 1), channel, voices([Some(message), None]))?;
            }
        }
        for (first, owner) in (0..).zip(Parameter::owners(channel.index())) {
            let owner_at = PARAMETERS + first * OWNER;
            // The numbers of the places before `at` are passed, and all of them where it is later.
            let from_id = at.saturating_sub(owner_at);
            if from_id >= OWNER {
                continue;
            }
            let mut parameter = |id: u16, value: ControlValue, had: Option<ControlValue>| {
                let slot = owner_at + u32::from(id);
                if had == Some(value) {
                    return ControlFlow::Continue(());
                }
                let Some(parameter) = Parameter::from_place(owner, id) else {
                    return ControlFlow::Continue(());
                };
                let message = match (parameter.rpn(), parameter.nrpn()) {
                    (Some(controller), _) => {
                        ChannelVoice::RegisteredController { controller, value }
                    }
                    (None, Some(controller)) => {
                        ChannelVoice::AssignableController { controller, value }
                    }
                    (None, None) => return ControlFlow::Continue(()),
                };
                wire(place(slot + 1), channel, voices([Some(message), None]))
            };
            // Both ends' lists are in the order of the numbers, which is the order of the places,
            // and are merged as they are, so that a chase that stops at a place passes none.
            // What the target was told and the source never goes back to the default, where the
            // parameter has one.
            let mut wanted = parameters_of(wanted_pools, owner, from_id).peekable();
            let mut kept = parameters_of(kept_pools, owner, from_id).peekable();
            loop {
                let id = match (wanted.peek(), kept.peek()) {
                    (Some(&(wanted, _)), Some(&(kept, _))) => wanted.min(kept),
                    (Some(&(id, _)), None) | (None, Some(&(id, _))) => id,
                    (None, None) => break,
                };
                let had = kept.next_if(|&(at, _)| at == id).map(|(_, value)| value);
                let value = match wanted.next_if(|&(at, _)| at == id) {
                    Some((_, value)) => Some(value),
                    None => Parameter::from_place(owner, id).and_then(Parameter::default_value),
                };
                if let Some(value) = value {
                    parameter(id, value, had)?;
                }
            }
        }
        if let Some((_, values)) = wanted_pools {
            let first_note = if values.is_empty_in(notes_of(channel)) {
                KEYS
            } else {
                at.saturating_sub(NOTES) / NOTE
            };
            for (key, note) in (0..)
                .zip((0..).map_while(NoteNumber::new))
                .skip(first_note as usize)
            {
                let owner = channel.index() * KEYS as usize + usize::from(note.get());
                for (id, value) in values.iter(owner) {
                    let slot = NOTES + key * NOTE + u32::from(id);
                    if slot < at
                        || kept_pools.and_then(|(_, kept)| kept.get(owner, id)) == Some(value)
                    {
                        continue;
                    }
                    if let Some(which) = PerNote::from_id(id)
                        && (!midi1 || which == PerNote::Pressure)
                    {
                        let message = per_note_message(note, which, value);
                        wire(place(slot + 1), channel, voices([Some(message), None]))?;
                    }
                }
            }
        }
        // Where the target's selection is not the source's, which the parameters above leave.
        if midi1 && at <= SELECTION {
            let messages = Wire::earlier_halves(source.selection, target.selection);
            if messages != [None, None] {
                wire(place(SELECTION + 1), channel, messages)?;
            }
        }
        if midi1 && at <= LAST_SELECTION {
            let messages = Wire::last_halves(source.selection, target.selection);
            if messages != [None, None] {
                wire(place(LAST_SELECTION + 1), channel, messages)?;
            }
        }
        // A Data Entry MSB by itself takes the LSB read last, so the target reads the
        // source's, or 0 where the source has none, where that changes no value by itself.
        let lsb = source.data_lsb.unwrap_or(U7::MIN);
        let differs = source.data_lsb != target.data_lsb
            && (source.data_lsb.is_some() || target.data_lsb != Some(U7::MIN));
        if midi1 && at <= DATA_LSB && differs && target.takes_data_lsb {
            let message = Wire::Control(ControllerNumber::DATA_ENTRY_LSB, lsb);
            wire(place(DATA_LSB + 1), channel, [Some(message), None])?;
        }
        // A Bank Select changes no sound until a Program Change, so the one that waits for it
        // goes last, after the bank of the chase's own Program Change.
        if midi1 && at <= BANK {
            let waiting = waits(&source);
            // Where the target takes what is written, its bank is already there, or the
            // message was skipped and never arrives.
            let will_wait = match (!taken).then(program_change).flatten() {
                Some(ChannelVoice::ProgramChange {
                    bank: Some(bank), ..
                }) => bank,
                _ => waits(&target),
            };
            // A Program Change the walk has yet to write can bring it.
            let brought = !taken
                && matches!(
                    program_change(),
                    Some(ChannelVoice::ProgramChange { bank: Some(_), .. })
                );
            if will_wait != waiting || unsaid_bank && !brought {
                let messages = Wire::selection(
                    (ControllerNumber::BANK_SELECT, waiting.msb),
                    (ControllerNumber::BANK_SELECT_LSB, waiting.lsb),
                );
                wire(place(BANK + 1), channel, messages)?;
            }
        }
    }
    ControlFlow::Continue(())
}

/// The parameters an end keeps for `owner`, by number, from `from_id` on.
/// Has `record` hold `count` of `kind`.
fn take_put_back<R: ChaseRecord>(record: &mut R, kind: PutBack, count: u32) {
    let mut had = *record.channel_voice().put_backs();
    had.set_count(kind, count);
    record.record_put_backs(had);
}

fn parameters_of<'a>(
    pools: Option<(&'a ValuePool, &'a ValuePool)>,
    owner: usize,
    from_id: u32,
) -> impl Iterator<Item = (u16, ControlValue)> + 'a {
    pools
        .into_iter()
        .flat_map(move |(parameters, _)| parameters.iter(owner))
        .skip_while(move |&(id, _)| u32::from(id) < from_id)
}

/// Messages of channel voice, as the walk hands them out.
fn voices(messages: [Option<ChannelVoice>; 2]) -> [Option<Wire>; 2] {
    messages.map(|message| message.map(Wire::Voice))
}

/// The per-note pool's owners of `channel`.
fn notes_of(channel: MidiChannel) -> Range<usize> {
    let first = channel.index() * KEYS as usize;
    first..first + KEYS as usize
}

/// The first step of the walk from `from` on.
fn first<S: Copy + Eq + core::hash::Hash, T: Copy + Eq + core::hash::Hash>(
    source: &End<'_, S>,
    target: &End<'_, T>,
    basic: &dyn Fn(MidiChannel) -> bool,
    protocol: Protocol,
    from: u32,
    alike: Set<MidiChannel>,
) -> Option<Found> {
    let mut first = None;
    let _: ControlFlow<()> = walk(
        source,
        target,
        basic,
        protocol,
        from,
        alike,
        true,
        &mut |found| {
            first = Some(found);
            ControlFlow::Break(())
        },
    );
    first
}

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
    /// Writes the messages that bring a fresh receiver of the same configuration to where the
    /// channels are.
    ///
    /// Use it to bring a new listener up to date. It writes what differs from the start, so a value
    /// that was moved and put back is not written:
    ///
    /// - a Mode message for a mode that changed;
    /// - each [`ChannelSettings`]'s messages ([`ChannelSettings::chase`]);
    /// - a Per-Note Pitch Bend Sensitivity (RPN 00/07) that differs from the configured one;
    /// - a waiting Portamento Control;
    /// - each [`Parameter`] and each per-note value ([`PerNote`]).
    ///
    /// A pedal or switch (CC 64 to 69) is written as the position the note rules have it in, with
    /// the value the channel was told where that says the same. There are at most
    /// [`Config::chase_messages`](crate::Config::chase_messages).
    ///
    /// Not carried: the notes, the keys Sostenuto caught, the controllers that are events, the
    /// key a portamento glides from, and the Master Tuning and Pitch Control, which are no
    /// channel messages. Nor is anything of the [`System`](crate::System): the time code, the
    /// song position and the song select say where the transport and the sync source are, and
    /// a Song Position written here would move another sequencer. No chase writes them.
    ///
    /// A controller number told here and nothing to the fresh receiver is written, also at the
    /// value it starts with; [`ChannelSettings::chase`] says what a chase writes of one, and the
    /// one difference it leaves in a target that was told more than this receiver.
    ///
    /// # Examples
    ///
    /// A second receiver catches up with Pitch Bend:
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
    /// use tutti_ump::Message;
    ///
    /// receiver.receive(channel, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// let mut late = Receiver::<u32>::new(Group::MIN, config);
    /// receiver.chase(|packet| {
    ///     if let Ok(Message::Midi2ChannelVoice(address, message)) = packet.decode() {
    ///         late.receive(address.channel, message, 2, |_| None);
    ///     }
    /// });
    /// assert_eq!(late.channel_pitch(channel), Semitones::new(2.0));
    /// ```
    pub fn chase(&self, emit: impl FnMut(Ump)) {
        // What `new` leaves in Mono: an instrument without the mode asked for starts in Poly.
        let mono = MidiChannel::all()
            .filter(|channel| self.start_modes[channel.index()].mono.is_some())
            .collect();
        // A new receiver's channels are at the configuration's start.
        let starts = [self.config.start; 16];
        let alike = MidiChannel::all()
            .filter(|&channel| {
                !self.own_starts.contains(channel) || *self.start(channel) == self.config.start
            })
            .collect();
        self.chase_new(&starts, alike, mono, emit);
    }

    /// Like [`chase`](Self::chase), for a target whose channels have this receiver's
    /// [starts](Self::start).
    ///
    /// What differs from each channel's start is written, and the Basic Channels in `mono` are
    /// in Mono there, the others in Poly. Omni is as configured, and a Mono channel has the
    /// number of channels [`new`](Self::new) gives it, or 1. It is for a layer that puts a
    /// device in a status of its own with [`set_start`](Self::set_start),
    /// [`reset_channel`](Self::reset_channel) and [`set_mono`](Self::set_mono).
    pub fn chase_from(&self, mono: Set<MidiChannel>, emit: impl FnMut(Ump)) {
        self.chase_new(&self.starts, MidiChannel::all().collect(), mono, emit);
    }

    /// Writes what brings a target at `starts`, with `mono` in Mono and told nothing, to where
    /// this receiver is.
    fn chase_new(
        &self,
        starts: &[ChannelSettings; 16],
        alike: Set<MidiChannel>,
        mono: Set<MidiChannel>,
        emit: impl FnMut(Ump),
    ) {
        let modes = |channel: MidiChannel| {
            let started = self.start_modes[channel.index()];
            ModeSettings {
                // The number of channels the start has, and 1 for a channel it has in Poly.
                mono: mono.contains(channel).then(|| {
                    started
                        .mono
                        .unwrap_or(const { NumberOfChannels::new(1).unwrap() })
                }),
                source: None,
                ..started
            }
        };
        let target = End::<u8>::Start {
            starts,
            modes: &modes,
        };
        self.write_all(&End::Of(self), &target, alike, emit);
    }

    /// Writes the messages that put a target back to the start of this receiver's
    /// configuration, where the target was told what this receiver was told: by the messages as
    /// they arrived here, or by a [`chase`](Self::chase).
    ///
    /// Call it before [`reset`](Self::reset): it reads what is to be returned from here, and after
    /// the reset nothing is. So the order is this call, then the reset; and a target that is
    /// behind is brought up with [`chase`](Self::chase) first. It changes nothing here.
    ///
    /// - a Mode message for a mode that differs from the start's;
    /// - the start's value of each [`ChannelSettings`] item that differs from it;
    /// - a pedal or switch (CC 64 to 69) that is down, or whose value differs;
    /// - a Per-Note Management with its reset flag for each note that has per-note values.
    ///
    /// Only what has a message that returns it is written. A target cannot be made untold, so a
    /// controller told here at the start's value is not written. A [`Parameter`] that was told is
    /// written its default where a specification gives one, which is so of the 3D Sound
    /// Controllers (RP-049). Any other stays at the target, as the program and the portamento
    /// source do where the start names none, since no message takes one away. There are at most
    /// [`Config::chase_messages`](crate::Config::chase_messages).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// use tutti_ump::Message;
    ///
    /// receiver.receive(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// let mut back = Vec::new();
    /// receiver.chase_to_start(|packet| back.push(packet.decode()));
    /// receiver.reset();
    /// let [Ok(Message::Midi2ChannelVoice(_, voice))] = back[..] else {
    ///     panic!("one message");
    /// };
    /// assert_eq!(voice, ChannelVoice::PitchBend(BendValue::CENTER));
    /// ```
    pub fn chase_to_start(&self, emit: impl FnMut(Ump)) {
        let modes = |channel: MidiChannel| self.start_modes[channel.index()];
        let source = End::<u8>::Start {
            starts: &self.starts,
            modes: &modes,
        };
        self.write_all(&source, &End::Of(self), MidiChannel::all().collect(), emit);
    }

    /// Writes [`chase_to_start`](Self::chase_to_start)'s messages of one channel, for before a
    /// [`reset_channel`](Self::reset_channel).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// // Nothing was told, so there is nothing to return.
    /// receiver.chase_channel_to_start(MidiChannel::MIN, |_| panic!("a message"));
    /// ```
    pub fn chase_channel_to_start(&self, channel: MidiChannel, mut emit: impl FnMut(Ump)) {
        self.chase_to_start(|packet| {
            if let Ok(Message::Midi2ChannelVoice(address, _)) = packet.decode()
                && address.channel == channel
            {
                emit(packet);
            }
        });
    }

    /// Writes what brings a target to where this receiver's channels are, a message at a time,
    /// and keeps in `record` what the target then has.
    ///
    /// `record` is what the target was told: a fresh [`Checkpoint`] for a fresh target, kept up
    /// with [`Checkpoint::record_sent`] for what you send it otherwise. Each message is recorded
    /// in it before `emit` gets it. `emit` returns [`ControlFlow::Break`] to say that it took that
    /// one and takes no more now; the call then returns `Break`, and the next call with the same
    /// `cursor` goes on. `Continue` returned here means the chase is over. Before you drop a
    /// cursor, [finish its message](Self::finish_message).
    ///
    /// The chase ends where `cursor` ends, not where the two are equal. A value `record` has no
    /// room for is handed out once and counted in [`Checkpoint::losses`]; and what no message
    /// takes away from a target stays there, as in [`chase_to_start`](Self::chase_to_start): a
    /// controller it was told cannot be made untold. A [`Parameter`] it has and this receiver
    /// lacks is written its default where a specification gives one, which is so of the 3D Sound
    /// Controllers (RP-049), and any other stays. Stop whenever you like: `record` says what the
    /// target has, so [`chase_to_start_paced`](Self::chase_to_start_paced) returns it from there.
    ///
    /// There are at most [`Config::chase_messages`](crate::Config::chase_messages), and one
    /// Per-Note Management more for each per-note value `record` has room for.
    ///
    /// `record` is any [record](ChaseRecord): a [`Checkpoint`], or a layer's own.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `record` has other room than this receiver. Nothing is written.
    ///
    /// # Examples
    ///
    /// One message for each call:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_midi_receiver::{ChaseCursor, Checkpoint, Config, Receiver};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// use core::ops::ControlFlow;
    ///
    /// receiver.receive(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// let mut told = Checkpoint::new(config);
    /// let mut cursor = ChaseCursor::default();
    /// let mut sent = 0;
    /// while receiver
    ///     .chase_paced(&mut told, &mut cursor, |_| {
    ///         sent += 1;
    ///         ControlFlow::Break(())
    ///     })?
    ///     .is_break()
    /// {}
    /// assert_eq!(sent, 1);
    /// assert_eq!(told, receiver.checkpoint());
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    pub fn chase_paced<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record.channel_voice())?;
        let mut emit = emit;
        if self
            .chase_put_backs_paced(record, u32::MAX, cursor, &mut emit)?
            .is_break()
        {
            return Ok(ControlFlow::Break(()));
        }
        let protocol = cursor.protocol;
        let alike = OnceCell::new();
        let flow = self.pace(record, cursor, emit, |record, from| {
            // A record of another start was written from that one.
            let alike = *alike.get_or_init(|| self.starts_alike(record.channel_voice()));
            first(
                &End::Of(self),
                &End::Of(record.channel_voice()),
                &|channel| self.is_basic(channel),
                protocol,
                from,
                alike,
            )
        });
        if flow.is_continue() {
            let mut had = *record.channel_voice().put_backs();
            had.set_counts(&self.put_backs);
            record.record_put_backs(had);
        }
        Ok(flow)
    }

    /// Writes what put values back since the record of the target last took it, of the kinds
    /// that came before `before` ([`PutBacks::last`]): what [`chase_paced`](Self::chase_paced)
    /// writes first. A layer above with kinds of its own calls it with the time of each, ahead
    /// of that one, so that all go in the order they came.
    ///
    /// Only for a record of an instrument that may stand anywhere
    /// ([`Checkpoint::for_unknown_instrument`](crate::Checkpoint::for_unknown_instrument)): a
    /// new one has nothing to be put back. It keeps its place in `cursor`, as the walk does.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityMismatch`] where [`chase_paced`](Self::chase_paced) does.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use core::ops::ControlFlow;
    /// # use tutti_midi_receiver::{Checkpoint, ChaseCursor, ChannelSettings, Config, Receiver};
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// let reset = ControllerNumber::RESET_ALL_CONTROLLERS;
    /// let reset = ChannelVoice::control_change(reset, ControlValue::MIN);
    /// source.receive(MidiChannel::MIN, reset, 1, |_| None);
    /// let mut told = Checkpoint::for_unknown_instrument(config);
    /// let mut packets = 0;
    /// let flow = source.chase_put_backs_paced(
    ///     &mut told,
    ///     u32::MAX,
    ///     &mut ChaseCursor::default(),
    ///     |_| {
    ///         packets += 1;
    ///         ControlFlow::Continue(())
    ///     },
    /// )?;
    /// assert_eq!((flow, packets), (ControlFlow::Continue(()), 1));
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    pub fn chase_put_backs_paced<R: ChaseRecord>(
        &self,
        record: &mut R,
        before: u32,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record.channel_voice())?;
        let group = cursor.group.unwrap_or(self.group);
        record.set_group(group);
        loop {
            if cursor.current.is_none() {
                // The second message of a place of the walk is the walk's to start.
                if cursor.pending.is_some() {
                    break;
                }
                let Some(next) = self.next_put_back(record, before, cursor) else {
                    break;
                };
                cursor.current = Some(next);
            }
            if self
                .write_packet(group, record, cursor, &mut emit)
                .is_break()
            {
                return Ok(ControlFlow::Break(()));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    /// The next message of the put-backs `record` lacks. The record takes the count of a kind
    /// with its last message, or here where that is not sent.
    fn next_put_back<R: ChaseRecord>(
        &self,
        record: &mut R,
        before: u32,
        cursor: &mut ChaseCursor,
    ) -> Option<(MidiChannel, Wire)> {
        let is_mine = |kind| matches!(kind, PutBack::Controllers(_) | PutBack::Notes(_));
        loop {
            if !record.channel_voice().has_unknown_start() {
                return None;
            }
            let (kind, step) = match cursor.putting {
                Some(putting) => putting,
                None => {
                    let had = record.channel_voice().put_backs();
                    (self.put_backs.next_due(had, before, is_mine)?.0, 0)
                }
            };
            let count = self.put_backs.count(kind);
            let (channel, message, then) = match kind {
                PutBack::Controllers(channel) => {
                    let (message, then) = self.controllers_put_back(record, channel, step);
                    (channel, message, then)
                }
                PutBack::Notes(channel) => {
                    let mut notes = (step..=127)
                        .filter_map(NoteNumber::new)
                        .filter(|&note| self.notes_reset[channel.index()].contains(note));
                    // MIDI 1.0 has no such message.
                    let note = notes.next().filter(|_| cursor.protocol == Protocol::Midi2);
                    let message = note.map(|note| PerNoteManagement::Reset.voice(note));
                    let then = notes.next().filter(|_| note.is_some()).map(NoteNumber::get);
                    (channel, message, then)
                }
                _ => return None,
            };
            let message = message.filter(|voice| {
                !record.skips_channel(channel) && !record.skips(channel, voice, cursor.protocol)
            });
            cursor.putting = then.map(|step| (kind, step));
            match (message, then) {
                (Some(voice), then) => {
                    cursor.mark = then.is_none().then_some((kind, count));
                    return Some((channel, Wire::Voice(voice)));
                }
                (None, None) => take_put_back(record, kind, count),
                (None, Some(_)) => {}
            }
        }
    }

    /// The message `step` of a Reset All Controllers of `channel`, and the step after it: the
    /// Mode messages the target lacks come ahead, as they say which channel takes it.
    fn controllers_put_back<R: ChaseRecord>(
        &self,
        record: &R,
        channel: MidiChannel,
        step: u8,
    ) -> (Option<ChannelVoice>, Option<u8>) {
        let value = match step {
            0 => ChannelValue::Omni,
            1 => ChannelValue::Mono,
            _ => {
                let reset = ControllerNumber::RESET_ALL_CONTROLLERS;
                let reset = ChannelVoice::control_change(reset, ControlValue::MIN);
                return (Some(reset), None);
            }
        };
        let source = End::<Id>::Of(self);
        let target = End::<u8>::Of(record.channel_voice());
        let (source, target) = (source.view(channel), target.view(channel));
        let differs = if value == ChannelValue::Omni {
            source.mode.omni != target.mode.omni
        } else {
            source.mode.mono != target.mode.mono
        };
        let item = ChannelItem::Value(value);
        let untold = source.told.contains(item) && !target.told.contains(item);
        let wanted = Channel {
            settings: *source.settings,
            mode: source.mode,
        };
        let message = wanted.message(item);
        let message = message.filter(|_| self.is_basic(channel) && (differs || untold));
        (message, Some(step + 1))
    }

    /// Writes the rest of the message `cursor` is part way through, and nothing more: `emit`
    /// takes each packet and breaks to stop, and the next call goes on. It writes nothing where
    /// the cursor is between two messages. The record has the message once its last packet is
    /// written.
    ///
    /// Call it before you drop a cursor, whose walk you will not finish.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `record` has other room than this receiver. Nothing is written.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{Config, Receiver};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Bank, ChannelVoice};
    /// # use tutti_midi1::U7;
    /// use core::ops::ControlFlow;
    /// use tutti_midi_receiver::{Checkpoint, ChaseCursor};
    /// use tutti_ump::stream::Protocol;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// // On MIDI 1.0 a program and its bank are two Bank Selects and a Program Change.
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// let program = ChannelVoice::ProgramChange {
    ///     program: U7::masked(5),
    ///     bank: Some(Bank { msb: U7::masked(1), lsb: U7::masked(2) }),
    /// };
    /// source.receive(MidiChannel::MIN, program, 1, |_| None);
    /// let (mut told, mut cursor) = (Checkpoint::new(config), ChaseCursor::new(Protocol::Midi1));
    /// let _ = source.chase_paced(&mut told, &mut cursor, |_| ControlFlow::Break(()))?;
    /// let mut rest = 0;
    /// let done = source.finish_message(&mut told, &mut cursor, |_| {
    ///     rest += 1;
    ///     ControlFlow::Continue(())
    /// })?;
    /// assert_eq!((done, rest), (ControlFlow::Continue(()), 2));
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    pub fn finish_message<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record.channel_voice())?;
        let group = cursor.group.unwrap_or(self.group);
        record.set_group(group);
        while cursor.current.is_some() {
            if self
                .write_packet(group, record, cursor, &mut emit)
                .is_break()
            {
                return Ok(ControlFlow::Break(()));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Writes what puts a target back to the start of this receiver's configuration, from what
    /// it was told as `record` keeps it, a message at a time: [`chase_paced`](Self::chase_paced)
    /// with the start as what is wanted.
    ///
    /// The target goes back to what it started with, which `record` keeps
    /// ([`Checkpoint::set_start`](crate::Checkpoint::set_start)). It reads this receiver for its
    /// configuration alone, so it can be called after a [`reset`](Self::reset) too.
    ///
    /// `record` is any [record](ChaseRecord): a [`Checkpoint`], or a layer's own.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `record` has other room than this receiver. Nothing is written.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_midi_receiver::{ChaseCursor, Checkpoint, Config, Receiver};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// use core::ops::ControlFlow;
    ///
    /// let mut told = Checkpoint::new(config);
    /// told.record_sent(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX));
    /// let mut cursor = ChaseCursor::default();
    /// let mut back = 0;
    /// let done = receiver.chase_to_start_paced(&mut told, &mut cursor, |_| {
    ///     back += 1;
    ///     ControlFlow::Continue(())
    /// })?;
    /// assert_eq!((done, back), (ControlFlow::Continue(()), 1));
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    pub fn chase_to_start_paced<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record.channel_voice())?;
        let modes = |channel: MidiChannel| self.start_modes[channel.index()];
        let protocol = cursor.protocol;
        Ok(self.pace(record, cursor, emit, |record, from| {
            // The target goes back to what it started with, which its record keeps.
            let record = record.channel_voice();
            let source = End::<u8>::Start {
                starts: &record.starts,
                modes: &modes,
            };
            first(
                &source,
                &End::Of(record),
                &|channel| self.is_basic(channel),
                protocol,
                from,
                MidiChannel::all().collect(),
            )
        }))
    }

    /// Lifts each pedal and switch (CC 64 to 69) that `record` says its target has down or on, a
    /// message at a time, and keeps that in `record`. Every other value stays, for a stop that
    /// keeps the sound of the place it stopped at.
    ///
    /// The messages are written in the protocol of `cursor`, on its Group, as
    /// [`chase_paced`](Self::chase_paced) writes them, and `emit` breaks as there. The cursor
    /// does not move: what was lifted is off in `record`, so the next call goes on by itself.
    ///
    /// `record` is any [record](ChaseRecord): a [`Checkpoint`], or a layer's own.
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
    /// # use tutti_midi_receiver::midi1::{MidiChannel, control_change::ControllerNumber};
    /// # use tutti_midi_receiver::midi1::receiver as midi1;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # use tutti_midi_receiver::{Checkpoint, Config, Receiver};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     ChannelSettings::DEFAULT,
    /// # );
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// use core::ops::ControlFlow;
    /// use tutti_midi_receiver::ChaseCursor;
    ///
    /// let damper = ControllerNumber::DAMPER_PEDAL;
    /// let mut told = Checkpoint::new(config);
    /// told.record_sent(
    ///     MidiChannel::MIN,
    ///     ChannelVoice::control_change(damper, ControlValue::MAX),
    /// );
    /// let mut lifted = 0;
    /// receiver.lift_switches(&mut told, &ChaseCursor::default(), |_| {
    ///     lifted += 1;
    ///     ControlFlow::Continue(())
    /// })?;
    /// assert_eq!(lifted, 1);
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    pub fn lift_switches<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &ChaseCursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record.channel_voice())?;
        // Its own places: what is lifted is recorded, so a `Break` needs no place kept.
        let mut walk = ChaseCursor {
            group: cursor.group,
            ..ChaseCursor::new(cursor.protocol)
        };
        Ok(self.pace(record, &mut walk, emit, |record, from| {
            next_down(record.channel_voice(), from)
        }))
    }

    fn pace<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
        step: impl Fn(&R, u32) -> Option<Found>,
    ) -> ControlFlow<()> {
        let group = cursor.group.unwrap_or(self.group);
        // The record reads and keeps a parameter selection by the Group written on.
        record.set_group(group);
        loop {
            if cursor.current.is_none() {
                let (channel, message) = match cursor.pending.take() {
                    Some(second) => second,
                    None => {
                        let found = (cursor.place != END)
                            .then(|| step(record, cursor.place))
                            .flatten();
                        let Some(found) = found else {
                            cursor.place = END;
                            return ControlFlow::Continue(());
                        };
                        cursor.place = found.next;
                        // A Bank Select that waits for the next Program Change is a message of
                        // the channel too, which a target may not take.
                        let asked = match found.message {
                            Wire::Voice(voice) => Some(voice),
                            Wire::Control(controller, value) => BANK_SELECTS
                                .contains(&controller)
                                .then(|| ChannelVoice::control_change(controller, value.into())),
                        };
                        if record.skips_channel(found.channel)
                            || asked.is_some_and(|voice| {
                                record.skips(found.channel, &voice, cursor.protocol)
                            })
                        {
                            continue;
                        }
                        cursor.pending = found.then.map(|message| (found.channel, message));
                        (found.channel, found.message)
                    }
                };
                cursor.current = Some((channel, message));
            }
            self.write_packet(group, record, cursor, &mut emit)?;
        }
    }

    /// Writes the next packet of the message `cursor` is part way through, if it has one, and
    /// has the record read it.
    fn write_packet<R: ChaseRecord>(
        &self,
        group: Group,
        record: &mut R,
        cursor: &mut ChaseCursor,
        emit: &mut impl FnMut(Ump) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        let Some((channel, message)) = cursor.current else {
            return ControlFlow::Continue(());
        };
        let packet = message.packet(group, channel, cursor.protocol, cursor.part);
        let Some((packet, last)) = packet else {
            cursor.current = None;
            cursor.part = 0;
            return ControlFlow::Continue(());
        };
        // The record of a MIDI 1.0 target reads each packet as the target does, as it reads
        // what the caller sends: the selection, and a Data Entry half that a new selection
        // ends. The message's own value is recorded whole below.
        // What a walk sends is counted as put back by its mark alone, once all of it is out.
        let had = *record.channel_voice().put_backs();
        if let Ok(Message::Midi1ChannelVoice(_, sent)) = packet.decode()
            && let Some(voice) = record.translate(channel, sent)
        {
            record.record_sent(channel, voice);
        }
        if last && let Wire::Voice(voice) = message {
            record.record_sent(channel, voice);
        }
        record.record_put_backs(had);
        if last {
            cursor.current = None;
            cursor.part = 0;
            if let Some((kind, count)) = cursor.mark.take() {
                take_put_back(record, kind, count);
            }
        } else {
            cursor.part = cursor.part.saturating_add(1);
        }
        emit(packet)
    }

    /// Hands every message of the walk from `source` to `target` to `emit`.
    fn write_all<S: Copy + Eq + core::hash::Hash, T: Copy + Eq + core::hash::Hash>(
        &self,
        source: &End<'_, S>,
        target: &End<'_, T>,
        alike: Set<MidiChannel>,
        mut emit: impl FnMut(Ump),
    ) {
        let basic = |channel| self.is_basic(channel);
        // The visitor breaks nowhere, so the walk ends where its places end.
        let protocol = Protocol::Midi2;
        let _: ControlFlow<()> = walk(
            source,
            target,
            &basic,
            protocol,
            0,
            alike,
            false,
            &mut |found| {
                for message in [Some(found.message), found.then].into_iter().flatten() {
                    if let Wire::Voice(voice) = message {
                        emit(self.packet(found.channel, voice));
                    }
                }
                ControlFlow::Continue(())
            },
        );
    }

    /// The parameter MIDI 1.0 input has selected on `channel`.
    fn selection(&self, channel: MidiChannel) -> ParameterSelection {
        self.translator.selection(Address {
            group: self.group,
            channel,
        })
    }

    /// The Data Entry LSB the next MSB on `channel` takes: a selected generator's last one, or
    /// one that came before its MSB.
    fn next_data_lsb(&self, channel: MidiChannel) -> Option<U7> {
        let address = Address {
            group: self.group,
            channel,
        };
        self.soundfont[channel.index()]
            .next_data_lsb()
            .or_else(|| self.translator.early_data_lsb(address))
    }

    /// Whether a Data Entry LSB on `channel` changes no value: a generator's, which only its MSB
    /// sets, or one that would wait for its MSB.
    fn takes_data_lsb(&self, channel: MidiChannel) -> bool {
        let address = Address {
            group: self.group,
            channel,
        };
        self.soundfont[channel.index()].next_data_lsb().is_some()
            || self.translator.takes_early_data_lsb(address)
    }

    fn packet(&self, channel: MidiChannel, message: ChannelVoice) -> Ump {
        let address = Address {
            group: self.group,
            channel,
        };
        Message::Midi2ChannelVoice(address, message).into()
    }

    /// Returns whether each pedal and switch of `channel` is down, in the order of
    /// [`SWITCH_CONTROLLERS`]: as the note rules have it, or, where they are only kept
    /// ([`PedalsAndModes::Keep`]), as the channel's controllers say.
    pub(super) fn switches(&self, channel: MidiChannel) -> [bool; 6] {
        if self.config.channel_notes.pedals_and_modes == PedalsAndModes::Keep {
            let settings = &self.channels[channel.index()];
            return SWITCH_CONTROLLERS.map(|controller| settings.controller(controller).is_on());
        }
        let notes = &self.notes;
        SWITCH_CONTROLLERS.map(|controller| match controller {
            ControllerNumber::DAMPER_PEDAL => notes.is_damper_down(channel),
            ControllerNumber::PORTAMENTO_ON_OFF => notes.is_portamento_on(channel),
            ControllerNumber::SOSTENUTO => notes.is_sostenuto_down(channel),
            ControllerNumber::SOFT_PEDAL => notes.is_soft_down(channel),
            ControllerNumber::LEGATO_FOOTSWITCH => notes.is_legato_on(channel),
            _ => notes.is_hold_2_down(channel),
        })
    }
}

pub(super) fn per_note_message(
    note: NoteNumber,
    which: PerNote,
    value: ControlValue,
) -> ChannelVoice {
    match which {
        PerNote::Bend => ChannelVoice::PerNotePitchBend {
            note,
            value: BendValue::new(value.get()),
        },
        PerNote::Pressure => ChannelVoice::PolyPressure { note, value },
        PerNote::Registered(controller) => ChannelVoice::RegisteredPerNoteController {
            note,
            controller: MaybeReserved::Value(controller),
            value,
        },
        PerNote::Assignable(controller) => ChannelVoice::AssignablePerNoteController {
            note,
            controller,
            value,
        },
    }
}
