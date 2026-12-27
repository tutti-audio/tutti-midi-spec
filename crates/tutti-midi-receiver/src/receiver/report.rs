//! The messages of a MIDI Message Report (M2-101 9.4 to 9.8), for one channel at a time.
//!
//! A report goes by kind, in the order of the bits of its three bitmaps, and each kind has
//! places of its own. The cursor is a kind and a place, so a responder writes as many messages
//! at a time as it has room for. The state read does not change while it is reported.

use alloc::boxed::Box;

use tutti_midi_set::{Set, Slot};
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::receiver::{ModeSettings, SWITCH_CONTROLLERS};
use tutti_midi1::system::{self, Common};
use tutti_ump::midi2::{ChannelVoice, ControlValue, Velocity};
use tutti_ump::stream::Protocol;
use tutti_ump::{Message, Ump};

use super::wire::Wire;
use super::{CapacityMismatch, Checkpoint, Config, NoteData, Receiver};
use crate::items::{ChannelItem, ChannelValue, DataController, Generator, ItemSet};
use crate::parameter::Parameter;
use crate::per_note::PerNote;
use crate::settings::{Channel, ChannelSettings};

/// A kind of the report's System Messages bitmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemKind {
    /// MIDI Time Code, as its eight quarter frames.
    TimeCode,
    /// Song Position Pointer.
    SongPosition,
    /// Song Select.
    SongSelect,
}

/// A kind of the report's Channel Controller Messages bitmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelKind {
    /// Pitch Bend.
    PitchBend,
    /// Control Change, the Channel Mode messages among them.
    ControlChange,
    /// Registered Controllers (RPN).
    Registered,
    /// Assignable Controllers (NRPN).
    Assignable,
    /// Program Change, with its bank.
    Program,
    /// Channel Pressure.
    Pressure,
}

/// A kind of the report's Note Data Messages bitmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteKind {
    /// Note On and Note Off.
    Notes,
    /// Poly Pressure.
    PolyPressure,
    /// Per-Note Pitch Bend, which only MIDI 2.0 has.
    PerNotePitchBend,
    /// Registered Per-Note Controllers, which only MIDI 2.0 has.
    RegisteredPerNote,
    /// Assignable Per-Note Controllers, which only MIDI 2.0 has.
    AssignablePerNote,
}

impl Slot for SystemKind {
    type Bits = u16;

    const SLOTS: u16 = 0b111;

    fn position(self) -> u8 {
        match self {
            Self::TimeCode => 0,
            Self::SongPosition => 1,
            Self::SongSelect => 2,
        }
    }

    fn from_position(position: u8) -> Option<Self> {
        [Self::TimeCode, Self::SongPosition, Self::SongSelect]
            .get(usize::from(position))
            .copied()
    }
}

impl Slot for ChannelKind {
    type Bits = u16;

    const SLOTS: u16 = 0b11_1111;

    fn position(self) -> u8 {
        match self {
            Self::PitchBend => 0,
            Self::ControlChange => 1,
            Self::Registered => 2,
            Self::Assignable => 3,
            Self::Program => 4,
            Self::Pressure => 5,
        }
    }

    fn from_position(position: u8) -> Option<Self> {
        [
            Self::PitchBend,
            Self::ControlChange,
            Self::Registered,
            Self::Assignable,
            Self::Program,
            Self::Pressure,
        ]
        .get(usize::from(position))
        .copied()
    }
}

impl Slot for NoteKind {
    type Bits = u16;

    const SLOTS: u16 = 0b1_1111;

    fn position(self) -> u8 {
        match self {
            Self::Notes => 0,
            Self::PolyPressure => 1,
            Self::PerNotePitchBend => 2,
            Self::RegisteredPerNote => 3,
            Self::AssignablePerNote => 4,
        }
    }

    fn from_position(position: u8) -> Option<Self> {
        [
            Self::Notes,
            Self::PolyPressure,
            Self::PerNotePitchBend,
            Self::RegisteredPerNote,
            Self::AssignablePerNote,
        ]
        .get(usize::from(position))
        .copied()
    }
}

/// The kinds of message a report asks for, or a device can report: the three bitmaps of M2-101
/// 9.5.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ReportKinds {
    /// The System Messages.
    pub system: Set<SystemKind>,
    /// The Channel Controller Messages.
    pub channel: Set<ChannelKind>,
    /// The Note Data Messages.
    pub note: Set<NoteKind>,
}

/// How much a report says (M2-101 9.5.1, Message Data Control).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReportAmount {
    /// What differs from the defaults, the program where one was selected, each Basic
    /// Channel's Mode, and the active notes. The Mode always goes: the Initiator is not told
    /// the device's power-up mode, so leaving it out would say nothing it can read.
    NonDefault,
    /// Every controller and setting, and a Note Off for each note that is not active.
    Full,
}

/// What a report is to carry.
#[derive(Clone, Copy, Debug)]
pub struct ReportRequest<'a> {
    /// How much.
    pub amount: ReportAmount,
    /// Which kinds. A caller that reports several channels names the system kinds for the first
    /// only.
    pub kinds: ReportKinds,
    /// The protocol the messages are written in.
    pub protocol: Protocol,
    /// The values that count as default in [`ReportAmount::NonDefault`]: M2-113's, or a
    /// Profile's. A parameter's default is what a reset list of the channel returns it to, and a
    /// per-note value's is the one that changes nothing.
    pub defaults: &'a ChannelSettings,
}

/// How far a report of one channel has come. Start with the default, one for each channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ReportCursor {
    section: u8,
    at: u32,
    /// Which message of the place.
    message: u8,
    /// Which packet of the message.
    part: u8,
    /// The place after that of the last Note On returned: the Note Offs go up to here.
    ons: u32,
}

impl ReportCursor {
    /// Ends the report early: after this [`ReportState::next_report`] returns only the Note
    /// Offs of the Note Ons it has returned that had none yet, and nothing where it returned no
    /// Note On (M2-101 9.7.2). Keep passing it the same channel and request.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1, channel_voice::NoteNumber};
    /// # use tutti_ump::{Group, midi2::{ChannelVoice, Velocity}};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// use tutti_midi_receiver::{
    ///     NoteKind, ReportAmount, ReportCursor, ReportKinds, ReportRequest, ReportState,
    /// };
    /// use tutti_midi_set::Set;
    /// use tutti_ump::stream::Protocol;
    ///
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let channel = MidiChannel::MIN;
    /// for (id, key) in [(1, 60), (2, 64)] {
    ///     let key = NoteNumber::new(key).unwrap();
    ///     let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    ///     receiver.receive(channel, on, id, |_| None);
    /// }
    /// let mut state = ReportState::new(config);
    /// receiver.report_state_into(&mut state)?;
    /// let request = ReportRequest {
    ///     amount: ReportAmount::NonDefault,
    ///     kinds: ReportKinds {
    ///         note: Set::from([NoteKind::Notes]),
    ///         ..ReportKinds::default()
    ///     },
    ///     protocol: Protocol::Midi2,
    ///     defaults: &ChannelSettings::DEFAULT,
    /// };
    /// let mut cursor = ReportCursor::default();
    /// // The Note On of the first note has gone out, and no other.
    /// state.next_report(channel, &request, &mut cursor);
    /// cursor.skip_to_note_offs();
    /// assert!(state.next_report(channel, &request, &mut cursor).is_some());
    /// assert!(state.next_report(channel, &request, &mut cursor).is_none());
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    pub fn skip_to_note_offs(&mut self) {
        // Among the Note Offs, or past the end, it goes on where it is.
        if self.section < NOTE_OFFS {
            self.section = NOTE_OFFS;
            self.at = 0;
            self.message = 0;
            self.part = 0;
        }
    }
}

/// The parts of a channel's report, in their order.
#[derive(Clone, Copy)]
enum Section {
    System,
    PitchBend,
    Controllers,
    Registered,
    RegisteredEnd,
    Assignable,
    AssignableEnd,
    Program,
    Pressure,
    NoteOns,
    /// The Note Offs of the notes that are not active, which a full report has.
    Inactive,
    PolyPressure,
    PerNoteBend,
    RegisteredPerNote,
    AssignablePerNote,
    /// The Note Off of each Note On.
    NoteOffs,
}

const SECTIONS: [Section; 16] = [
    Section::System,
    Section::PitchBend,
    Section::Controllers,
    Section::Registered,
    Section::RegisteredEnd,
    Section::Assignable,
    Section::AssignableEnd,
    Section::Program,
    Section::Pressure,
    Section::NoteOns,
    Section::Inactive,
    Section::PolyPressure,
    Section::PerNoteBend,
    Section::RegisteredPerNote,
    Section::AssignablePerNote,
    Section::NoteOffs,
];

/// The place of [`Section::NoteOffs`] in [`SECTIONS`], the last.
const NOTE_OFFS: u8 = 15;
const _: () = assert!(
    SECTIONS.len() == NOTE_OFFS as usize + 1
        && matches!(SECTIONS[NOTE_OFFS as usize], Section::NoteOffs)
);

/// The messages of one place.
enum Messages {
    System(Common),
    Channel([Option<Wire>; 2]),
}

fn voice(message: ChannelVoice) -> Messages {
    Messages::Channel([Some(Wire::Voice(message)), None])
}

/// The Registered Controllers that are settings, in the order of their numbers.
const REGISTERED: [ChannelValue; 7] = [
    ChannelValue::PitchBendSensitivity,
    ChannelValue::FineTuning,
    ChannelValue::CoarseTuning,
    ChannelValue::TuningProgram,
    ChannelValue::TuningBank,
    ChannelValue::ModulationDepthRange,
    ChannelValue::PerNotePitchBendSensitivity,
];

/// The velocity of a report's Note Off, MIDI 1.0's for a release with none.
const RELEASE: Velocity = Velocity::new(0x8000);

/// The places of the ids of one Note Number.
const IDS: u32 = 65_536;

/// A note that had no Note Off.
type Active = (MidiChannel, NoteNumber, NoteData);

/// What a MIDI Message Report reads: a receiver's [`Checkpoint`] and its active notes, taken at
/// one moment with [`Receiver::report_state_into`].
///
/// Make it once, at the start, and write into it for each report: it does not change while the
/// report is written, whatever the receiver is told.
///
/// # Examples
///
/// ```
/// # use core::num::NonZeroUsize;
/// # use tutti_midi_receiver::{ChannelSettings, Config, Receiver};
/// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1, channel_voice::NoteNumber};
/// # use tutti_ump::{Group, midi2::{ChannelVoice, Velocity}};
/// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
/// # let config = Config::new(notes, ChannelSettings::DEFAULT);
/// use tutti_midi_receiver::{
///     ReportAmount, ReportCursor, ReportRequest, ReportState,
/// };
/// use tutti_ump::stream::Protocol;
///
/// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
/// let channel = MidiChannel::MIN;
/// let on = ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000));
/// receiver.receive(channel, on, 1, |_| None);
///
/// let mut state = ReportState::new(config);
/// receiver.report_state_into(&mut state)?;
/// let request = ReportRequest {
///     amount: ReportAmount::NonDefault,
///     kinds: state.reportable(Protocol::Midi2),
///     protocol: Protocol::Midi2,
///     defaults: &ChannelSettings::DEFAULT,
/// };
/// let mut cursor = ReportCursor::default();
/// let mut messages = 0;
/// while state.next_report(channel, &request, &mut cursor).is_some() {
///     messages += 1;
/// }
/// // The two messages of the channel's Mode, and the note's On and Off.
/// assert_eq!(messages, 4);
/// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
/// ```
#[derive(Clone, Debug)]
pub struct ReportState {
    record: Checkpoint,
    /// The active notes, oldest first, and `None` after the last.
    notes: Box<[Option<Active>]>,
}

impl ReportState {
    /// Creates the state of a receiver that has been told nothing, with the room `config` asks
    /// for. It allocates.
    ///
    /// # Examples
    ///
    /// See the example on [`ReportState`].
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self {
            record: Checkpoint::new(config),
            notes: (0..config.channel_notes.notes.get())
                .map(|_| None)
                .collect(),
        }
    }

    /// Returns what a report over `protocol` can carry, for the Reply's bitmaps: of the system
    /// kinds, those the receiver was told, the time code once all eight of its quarter frames
    /// have arrived; and on MIDI 1.0 no per-note pitch bend or per-note controller.
    ///
    /// # Examples
    ///
    /// See the example on [`ReportState`].
    #[must_use]
    pub fn reportable(&self, protocol: Protocol) -> ReportKinds {
        let told = self.record.system();
        let system = [
            (
                SystemKind::TimeCode,
                told.time_code.quarter_frames().is_some(),
            ),
            (SystemKind::SongPosition, told.song_position.is_some()),
            (SystemKind::SongSelect, told.song_select.is_some()),
        ];
        let note = match protocol {
            Protocol::Midi1 => Set::from([NoteKind::Notes, NoteKind::PolyPressure]),
            Protocol::Midi2 => Set::from([
                NoteKind::Notes,
                NoteKind::PolyPressure,
                NoteKind::PerNotePitchBend,
                NoteKind::RegisteredPerNote,
                NoteKind::AssignablePerNote,
            ]),
        };
        ReportKinds {
            system: system
                .into_iter()
                .filter_map(|(kind, has)| has.then_some(kind))
                .collect(),
            channel: Set::from([
                ChannelKind::PitchBend,
                ChannelKind::ControlChange,
                ChannelKind::Registered,
                ChannelKind::Assignable,
                ChannelKind::Program,
                ChannelKind::Pressure,
            ]),
            note,
        }
    }

    /// Returns the next message of the report on `channel`, and moves `cursor` past it; `None`
    /// at its end. Pass the same `request` until then.
    ///
    /// The order is that of the bitmaps (M2-101 9.5): the system messages; Pitch Bend, Control
    /// Change with each paired MSB before its LSB (a controller told as a 32-bit word goes as
    /// that word alone), RPN, NRPN, Program Change and Channel Pressure; then a Note On for each
    /// active note, Poly Pressure and the per-note values, and last the Note Off of each Note On.
    /// A full report has a Note Off for each other key after the Note Ons. On MIDI 1.0 the Null
    /// Function follows a channel's RPN and its NRPN.
    ///
    /// # Examples
    ///
    /// See the example on [`ReportState`].
    pub fn next_report(
        &self,
        channel: MidiChannel,
        request: &ReportRequest<'_>,
        cursor: &mut ReportCursor,
    ) -> Option<Ump> {
        let group = self.record.record.group;
        // Each turn goes on to a later packet, message, place or section.
        loop {
            let section = *SECTIONS.get(usize::from(cursor.section))?;
            let found = self.find(section, channel, request, cursor.at);
            // A Note Off is for a Note On that went out.
            let found = found
                .filter(|&(next, _)| !matches!(section, Section::NoteOffs) || next <= cursor.ons);
            let Some((next, found)) = found else {
                cursor.section = cursor.section.saturating_add(1);
                cursor.at = 0;
                continue;
            };
            let messages = match found {
                Messages::System(message) => {
                    cursor.at = next;
                    let message = system::Message::Common(message);
                    return Some(Message::System(group, message).into());
                }
                Messages::Channel(messages) => messages,
            };
            let Some(&Some(message)) = messages.get(usize::from(cursor.message)) else {
                cursor.at = next;
                cursor.message = 0;
                continue;
            };
            let Some((packet, last)) =
                message.packet(group, channel, request.protocol, cursor.part)
            else {
                cursor.message = cursor.message.saturating_add(1);
                cursor.part = 0;
                continue;
            };
            if last {
                cursor.message = cursor.message.saturating_add(1);
                cursor.part = 0;
            } else {
                cursor.part = cursor.part.saturating_add(1);
            }
            if matches!(section, Section::NoteOns) {
                cursor.ons = next;
            }
            return Some(packet);
        }
    }

    /// The first place of `section` from `at` on that says something, and the place after it.
    fn find(
        &self,
        section: Section,
        channel: MidiChannel,
        request: &ReportRequest<'_>,
        at: u32,
    ) -> Option<(u32, Messages)> {
        let kinds = &request.kinds;
        let channel_kind = |kind| kinds.channel.contains(kind);
        let note_kind = |kind| kinds.note.contains(kind);
        let full = request.amount == ReportAmount::Full;
        let midi1 = request.protocol == Protocol::Midi1;
        match section {
            Section::System => self.find_system(kinds.system, at),
            Section::PitchBend => {
                let item = ChannelItem::Value(ChannelValue::PitchBend);
                self.find_setting(channel, item, request, at)
                    .filter(|_| channel_kind(ChannelKind::PitchBend))
            }
            Section::Controllers if channel_kind(ChannelKind::ControlChange) => {
                self.find_controller(channel, request, at)
            }
            Section::Registered if channel_kind(ChannelKind::Registered) => {
                self.find_parameter(channel, request, at, false)
            }
            Section::Assignable if channel_kind(ChannelKind::Assignable) => {
                self.find_parameter(channel, request, at, true)
            }
            Section::RegisteredEnd => {
                let any = midi1
                    && at == 0
                    && self
                        .find(Section::Registered, channel, request, 0)
                        .is_some();
                any.then(|| (1, Messages::Channel(Wire::null_registered())))
            }
            Section::AssignableEnd => {
                let any = midi1
                    && at == 0
                    && self
                        .find(Section::Assignable, channel, request, 0)
                        .is_some();
                any.then(|| (1, Messages::Channel(Wire::null_assignable())))
            }
            Section::Program => {
                // A program has no default: one that was selected is reported.
                let item = ChannelItem::Value(ChannelValue::Program);
                let message = self.record.record.channels[channel.index()].message(item)?;
                (at == 0 && channel_kind(ChannelKind::Program)).then(|| (1, voice(message)))
            }
            Section::Pressure => {
                let item = ChannelItem::Value(ChannelValue::Pressure);
                self.find_setting(channel, item, request, at)
                    .filter(|_| channel_kind(ChannelKind::Pressure))
            }
            Section::NoteOns if note_kind(NoteKind::Notes) => {
                let (next, note, data) = self.find_note(channel, at)?;
                let on = ChannelVoice::NoteOn {
                    note,
                    velocity: data.velocity,
                    attribute: data.attribute,
                };
                Some((next, voice(on)))
            }
            Section::NoteOffs if note_kind(NoteKind::Notes) => {
                let (next, note, _) = self.find_note(channel, at)?;
                Some((next, voice(ChannelVoice::note_off(note, RELEASE))))
            }
            Section::Inactive if full && note_kind(NoteKind::Notes) => {
                let active = |key| {
                    let mut notes = self.notes.iter().map_while(Option::as_ref);
                    notes.any(|&(on, note, _)| on == channel && note == key)
                };
                let key = (at..)
                    .map_while(|key| NoteNumber::new(u8::try_from(key).ok()?))
                    .find(|&key| !active(key))?;
                let off = ChannelVoice::note_off(key, RELEASE);
                Some((u32::from(key.get()) + 1, voice(off)))
            }
            Section::PolyPressure if note_kind(NoteKind::PolyPressure) => {
                self.find_per_note(channel, full, at, |which| which == PerNote::Pressure)
            }
            Section::PerNoteBend if note_kind(NoteKind::PerNotePitchBend) && !midi1 => {
                self.find_per_note(channel, full, at, |which| which == PerNote::Bend)
            }
            Section::RegisteredPerNote if note_kind(NoteKind::RegisteredPerNote) && !midi1 => self
                .find_per_note(channel, full, at, |which| {
                    matches!(which, PerNote::Registered(_))
                }),
            Section::AssignablePerNote if note_kind(NoteKind::AssignablePerNote) && !midi1 => self
                .find_per_note(channel, full, at, |which| {
                    matches!(which, PerNote::Assignable(_))
                }),
            Section::Controllers
            | Section::Registered
            | Section::Assignable
            | Section::NoteOns
            | Section::NoteOffs
            | Section::Inactive
            | Section::PolyPressure
            | Section::PerNoteBend
            | Section::RegisteredPerNote
            | Section::AssignablePerNote => None,
        }
    }

    fn find_system(&self, kinds: Set<SystemKind>, at: u32) -> Option<(u32, Messages)> {
        let told = self.record.system();
        (at..10).find_map(|place| {
            let message = match place {
                8 => kinds
                    .contains(SystemKind::SongPosition)
                    .then_some(told.song_position?)
                    .map(Common::SongPositionPointer),
                9 => kinds
                    .contains(SystemKind::SongSelect)
                    .then_some(told.song_select?)
                    .map(Common::SongSelect),
                _ => kinds
                    .contains(SystemKind::TimeCode)
                    .then_some(told.time_code.quarter_frames()?)
                    .and_then(|frames| frames.get(usize::try_from(place).ok()?).copied())
                    .map(Common::QuarterFrame),
            };
            Some((place + 1, Messages::System(message?)))
        })
    }

    /// The settings `request` reports: all of them, or those that differ from its defaults.
    fn reported(&self, channel: MidiChannel, request: &ReportRequest<'_>) -> ItemSet {
        let mut items = ItemSet::EMPTY;
        match request.amount {
            ReportAmount::Full => ChannelItem::all().for_each(|item| items.insert(item)),
            ReportAmount::NonDefault => {
                let settings = &self.record.record.channels[channel.index()];
                let mut differ = ItemSet::EMPTY;
                settings.differences(request.defaults, &mut differ);
                // A controller told its default value is at its default, however it was told.
                for item in differ.iter() {
                    let at_default = matches!(item, ChannelItem::Controller(controller)
                        if settings.controller(controller.get())
                            == request.defaults.controller(controller.get()));
                    if !at_default {
                        items.insert(item);
                    }
                }
            }
        }
        items
    }

    /// The one place of a setting that is a kind of its own.
    fn find_setting(
        &self,
        channel: MidiChannel,
        item: ChannelItem,
        request: &ReportRequest<'_>,
        at: u32,
    ) -> Option<(u32, Messages)> {
        let settings = &self.record.record.channels[channel.index()];
        (at == 0 && self.reported(channel, request).contains(item))
            .then(|| settings.message(item))?
            .map(|message| (1, voice(message)))
    }

    /// The Control Changes: a place for each number, each MSB (0 to 31) just before that of its
    /// LSB, and the rest by number. The place of an MSB writes its LSB too.
    fn find_controller(
        &self,
        channel: MidiChannel,
        request: &ReportRequest<'_>,
        at: u32,
    ) -> Option<(u32, Messages)> {
        let receiver = &self.record.record;
        let settings = &receiver.channels[channel.index()];
        // What the device is doing, not what it was asked (section 9.7.2).
        let mode = receiver.notes.mode_settings_in_use(channel);
        let down = receiver.switches(channel);
        let items = self.reported(channel, request);
        let full = request.amount == ReportAmount::Full;
        // A Mode is Omni and Poly or Mono together, so both messages go, and only a Basic
        // Channel has one.
        let modes = receiver.is_basic(channel);
        let of_mode = |value, mode: ModeSettings| {
            let wanted = Channel {
                settings: *settings,
                mode,
            };
            wanted.message(ChannelItem::Value(value))
        };
        (at..128).find_map(|place| {
            let slot = u8::try_from(place).ok()?;
            let number = match slot {
                0..64 => slot / 2 + 32 * (slot % 2),
                _ => slot,
            };
            let controller = ControllerNumber::new(number)?;
            let switch = SWITCH_CONTROLLERS.iter().position(|&at| at == controller);
            let messages = if let Some(index) = switch {
                let current = settings.controller(controller);
                let value = match (down.get(index).copied()?, current.is_on()) {
                    (true, false) => ControlValue::MAX,
                    (false, true) => ControlValue::MIN,
                    _ => current,
                };
                let differs = full || value != request.defaults.controller(controller);
                [
                    differs.then(|| ChannelVoice::control_change(controller, value)),
                    None,
                ]
            } else {
                match controller {
                    ControllerNumber::PORTAMENTO_CONTROL => {
                        let source = mode.source.is_some();
                        let message = source
                            .then(|| of_mode(ChannelValue::PortamentoSource, mode))
                            .flatten();
                        [message, None]
                    }
                    ControllerNumber::LOCAL_CONTROL => {
                        let item = ChannelItem::Value(ChannelValue::LocalControl);
                        let message = items.contains(item).then(|| settings.message(item));
                        [message.flatten(), None]
                    }
                    ControllerNumber::OMNI_MODE_OFF => {
                        let message = modes.then(|| of_mode(ChannelValue::Omni, mode));
                        [message.flatten(), None]
                    }
                    ControllerNumber::MONO_MODE_ON => {
                        let message = modes.then(|| of_mode(ChannelValue::Mono, mode));
                        [message.flatten(), None]
                    }
                    _ => controller_messages(settings, items, DataController::new(controller)?),
                }
            };
            let messages = messages.map(|message| message.map(Wire::Voice));
            messages[0]
                .is_some()
                .then_some((place + 1, Messages::Channel(messages)))
        })
    }

    /// The Registered or the Assignable Controllers: the settings among them, then the
    /// parameters in the order of their numbers.
    fn find_parameter(
        &self,
        channel: MidiChannel,
        request: &ReportRequest<'_>,
        at: u32,
        assignable: bool,
    ) -> Option<(u32, Messages)> {
        let receiver = &self.record.record;
        let settings = &receiver.channels[channel.index()];
        let items = self.reported(channel, request);
        let setting = |place: u32| {
            let place = usize::try_from(place).ok()?;
            if assignable {
                let number = u8::try_from(place).ok()?;
                Generator::new(number).map(ChannelItem::Generator)
            } else {
                REGISTERED.get(place).copied().map(ChannelItem::Value)
            }
        };
        let settings_places = if assignable {
            u32::try_from(tutti_ump::soundfont_nrpn::GENERATORS).ok()?
        } else {
            u32::try_from(REGISTERED.len()).ok()?
        };
        let found = (at..settings_places).find_map(|place| {
            let item = setting(place).filter(|&item| items.contains(item))?;
            Some((place + 1, voice(settings.message(item)?)))
        });
        if found.is_some() {
            return found;
        }

        let [registered, other] = Parameter::owners(channel.index());
        let owner = if assignable { other } else { registered };
        let lists = receiver.reset_lists[channel.index()];
        receiver.parameters.iter(owner).find_map(|(id, value)| {
            let place = settings_places + u32::from(id);
            if place < at {
                return None;
            }
            let parameter = Parameter::from_place(owner, id)?;
            let is_default = lists
                .parameters(ControlValue::MIN)
                .any(|neutral| neutral == (parameter, value));
            if is_default && request.amount == ReportAmount::NonDefault {
                return None;
            }
            let message = match (parameter.rpn(), parameter.nrpn()) {
                (Some(controller), _) => ChannelVoice::RegisteredController { controller, value },
                (None, Some(controller)) => {
                    ChannelVoice::AssignableController { controller, value }
                }
                (None, None) => return None,
            };
            Some((place + 1, voice(message)))
        })
    }

    /// The `at`th active note or a later one of `channel`.
    fn find_note(&self, channel: MidiChannel, at: u32) -> Option<(u32, NoteNumber, NoteData)> {
        (at..)
            .zip(self.notes.iter().skip(usize::try_from(at).ok()?))
            .map_while(|(place, note)| Some((place, (*note)?)))
            .find(|&(_, (on, ..))| on == channel)
            .map(|(place, (_, note, data))| (place + 1, note, data))
    }

    /// The per-note values of one kind, by Note Number.
    fn find_per_note(
        &self,
        channel: MidiChannel,
        full: bool,
        at: u32,
        of_kind: impl Fn(PerNote) -> bool,
    ) -> Option<(u32, Messages)> {
        let values = self.record.record.output.per_note.stored();
        let first = u8::try_from(at / IDS).ok()?;
        (first..).map_while(NoteNumber::new).find_map(|note| {
            let owner = channel.index() * 128 + usize::from(note.get());
            values.iter(owner).find_map(|(id, value)| {
                let place = u32::from(note.get()) * IDS + u32::from(id);
                let which = PerNote::from_id(id).filter(|&which| of_kind(which))?;
                let told = full || !which.is_neutral(value);
                (place >= at && told).then(|| {
                    (
                        place + 1,
                        voice(super::chase::per_note_message(note, which, value)),
                    )
                })
            })
        })
    }
}

/// The messages of the place of `controller`, of which `items` are reported (M2-101 9.7.2).
///
/// A controller read as a pair is its MSB, then its LSB. One told as a 32-bit word is that word
/// alone: an LSB after it would change it.
fn controller_messages(
    settings: &ChannelSettings,
    items: ItemSet,
    controller: DataController,
) -> [Option<ChannelVoice>; 2] {
    let item = ChannelItem::Controller(controller);
    let own = items
        .contains(item)
        .then(|| settings.message(item))
        .flatten();
    match controller.get().lsb().and_then(DataController::new) {
        Some(lsb) if own.is_some() && settings.pair_of(controller).1 => {
            [own, settings.message(ChannelItem::Controller(lsb))]
        }
        // An LSB goes in its MSB's place, or nowhere.
        None if controller.paired_msb().is_some() => [None, None],
        _ => [own, None],
    }
}

impl ReportState {
    /// Takes a message as told on `channel` since the state was written, as
    /// [`Checkpoint::record_sent`] does: for a layer that keeps a value this receiver was not
    /// given. The active notes stay as written.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let config = Config::new(notes, ChannelSettings::DEFAULT);
    /// use tutti_midi_receiver::{Config, ReportAmount, ReportCursor, ReportRequest, ReportState};
    /// use tutti_ump::stream::Protocol;
    ///
    /// let mut state = ReportState::new(config);
    /// state.record_sent(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX));
    /// let request = ReportRequest {
    ///     amount: ReportAmount::NonDefault,
    ///     kinds: state.reportable(Protocol::Midi2),
    ///     protocol: Protocol::Midi2,
    ///     defaults: &ChannelSettings::DEFAULT,
    /// };
    /// let mut cursor = ReportCursor::default();
    /// let mut messages = 0;
    /// while state.next_report(MidiChannel::MIN, &request, &mut cursor).is_some() {
    ///     messages += 1;
    /// }
    /// // The two messages of the channel's Mode, and the bend.
    /// assert_eq!(messages, 3);
    /// ```
    pub fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        self.record.record_sent(channel, message);
    }
}

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
    /// Writes into `state` what a MIDI Message Report of this moment reads: what a
    /// [`checkpoint`](Self::checkpoint) has and the active notes. It allocates nothing.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `state` has other room than this receiver. Nothing is written.
    ///
    /// # Examples
    ///
    /// See the example on [`ReportState`].
    pub fn report_state_into(&self, state: &mut ReportState) -> Result<(), CapacityMismatch> {
        let notes = self.config.channel_notes.notes;
        if state.notes.len() != notes.get() {
            return Err(CapacityMismatch::Notes {
                state: state.notes.len(),
                receiver: notes.get(),
            });
        }
        self.checkpoint_into(&mut state.record)?;
        state.record.record.reset_lists = self.reset_lists;
        let mut active = self.notes.active_notes();
        for slot in &mut state.notes {
            *slot = active
                .next()
                .map(|(channel, key)| (channel, key.key, key.velocity));
        }
        Ok(())
    }
}
