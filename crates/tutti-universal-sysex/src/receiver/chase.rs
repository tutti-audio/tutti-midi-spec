//! The messages that bring another receiver to where this one is.
//!
//! Each tuning is written with the message of fewest SysEx7 packets that a receiver takes it
//! from. The Non-Real Time tuning messages are used, which move no sounding note (CA-020,
//! CA-021).

use core::ops::ControlFlow;

use tutti_midi_receiver as channel_voice;
use tutti_midi_receiver::{ChannelItem, DataController, PutBack, PutBacks, ValuePool};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::stream::Protocol;
use tutti_ump::translation::Translation;
use tutti_ump::{Address, Group, Message, Ump, sysex7};
use tutti_units::{Cents, Semitones};

use super::{CapacityMismatch, Checkpoint, Dls, Receiver, Told};
use crate::controller_destination_setting::{
    self as setting, ControlChange, ControlSource, Ranges, Routing,
};
use crate::device_control::master::{Master, MasterSettings};
use crate::key_based_instrument_control as key_based;
use crate::scalable_polyphony::{ChannelMip, MipTable, MipValue};
use crate::tuning::{
    FrequencyData, KeyChange, KeyChanges, KeyTable, Name, NonRealTime, Offsets, ScaleOctave,
    SingleNoteTuningChangeBank, Store,
};
use crate::universal::write::Payload;
use crate::{Addressed, Read, Recipient, Universal, dls, universal};

/// What a chase's target was told, for [`Receiver::chase_paced`]: the channel voice record
/// ([`channel_voice::ChaseRecord`](tutti_midi_receiver::ChaseRecord)) and what Universal
/// messages give a receiver.
///
/// A [`Checkpoint`] is one. A layer that keeps more state than a [`Receiver`] implements it for
/// its own record, so that the walk hands it every message it sends.
///
/// # Examples
///
/// See the example on [`Receiver::chase_paced`].
pub trait ChaseRecord: channel_voice::ChaseRecord {
    /// Returns what the target has, as a receiver that keeps no note.
    fn universal_receiver(&self) -> &Receiver<u8>;

    /// Takes a Universal message sent to the target, as
    /// [`Checkpoint::record_sent_universal`] does.
    fn record_sent_universal(&mut self, sent: &Addressed);

    /// Whether the walk leaves the Channel Pressure and Control Change routings of `channel`,
    /// and the routed controller's position, to whoever keeps this record.
    ///
    /// A record that returns `true` sends them itself, before or after the walk, and records
    /// what it sends: [`Receiver::chase_paced`] writes none of them, so the target has of them
    /// only what that keeper brought it. The Poly Pressure routing is still the walk's.
    fn skips_routing(&self, _channel: MidiChannel) -> bool {
        false
    }
}

impl ChaseRecord for Checkpoint {
    fn universal_receiver(&self) -> &Receiver<u8> {
        &self.record
    }

    fn record_sent_universal(&mut self, sent: &Addressed) {
        Checkpoint::record_sent_universal(self, sent);
    }
}

impl channel_voice::ChaseRecord for Checkpoint {
    fn channel_voice(&self) -> &tutti_midi_receiver::Receiver<u8> {
        &self.record.channel_voice
    }

    fn set_group(&mut self, group: Group) {
        self.record.channel_voice.set_group(group);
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
        self.record.channel_voice.set_put_backs(put_backs);
    }

    // A value sent to a routed controller would be its position. Over MIDI 1.0 a parameter is
    // a Data Entry, which a target that routes it takes for the position.
    fn skips(&self, channel: MidiChannel, message: &ChannelVoice, protocol: Protocol) -> bool {
        let routed = |controller| self.record.is_routed_controller(channel, controller);
        match *message {
            ChannelVoice::ControlChange { controller, .. } => routed(controller),
            ChannelVoice::RegisteredController { .. }
            | ChannelVoice::AssignableController { .. } => {
                protocol == Protocol::Midi1 && routed(ControllerNumber::DATA_ENTRY_MSB)
            }
            _ => false,
        }
    }
}

/// The SysEx7 packets of a Key-Based Tuning Dump (`08 04`): 407 bytes.
pub const TUNING_DUMP_PACKETS: usize = 68;
/// The most SysEx7 packets of a Scale/Octave Tuning message: the two byte form's 31 bytes.
pub const SCALE_OCTAVE_PACKETS: usize = 6;
/// The most keys a Single Note Tuning Change names in fewer packets than a dump takes: its 7
/// bytes and 4 a key.
const MOST_CHANGES: usize = 99;

/// The whole number of `0..=most` nearest `steps`, found by halving.
fn nearest(steps: f64, most: u16) -> u16 {
    let (mut low, mut high) = (0, most);
    while low < high {
        let middle = low + (high - low) / 2;
        if f64::from(middle) + 0.5 < steps {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

/// The one byte offsets that are `offsets`, if any are.
fn one_byte(offsets: [Semitones; 12]) -> Option<Offsets<U7>> {
    let mut steps = Offsets::<U7>::ZERO;
    for (step, offset) in steps.0.iter_mut().zip(offsets) {
        let near = nearest(offset.get() * 100.0 + 64.0, u16::from(U7::MAX.get()));
        *step = u8::try_from(near).ok().and_then(U7::new)?;
    }
    let exact =
        steps.0.iter().zip(offsets).all(|(step, offset)| {
            Cents::new(f64::from(step.get()) - 64.0).to_semitones() == offset
        });
    exact.then_some(steps)
}

/// The two byte offsets nearest `offsets`.
fn two_byte(offsets: [Semitones; 12]) -> Offsets<U14> {
    Offsets(offsets.map(|offset| {
        let steps = offset.get() * 100.0 * 16_384.0 / 200.0 + 8192.0;
        U14::new(nearest(steps, U14::MAX.get())).unwrap_or(U14::CENTER)
    }))
}

/// Where a [paced chase](Receiver::chase_paced) is: the next thing to compare, and the message
/// it is in the middle of. It is the caller's, about 600 bytes, and a new one starts a new walk.
///
/// # Examples
///
/// See the example on [`Receiver::chase_paced`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChaseCursor {
    stage: Stage,
    place: u32,
    protocol: Protocol,
    group: Option<Group>,
    base: channel_voice::ChaseCursor,
    sending: Option<Sending>,
    /// What the record holds once the message out is all of it.
    mark: Option<(PutBack, u32)>,
    /// The Universal message being sent, encoded once.
    payload: Payload,
    /// Whether the walk ends with the tuning programs no channel selects.
    unselected: bool,
}

impl ChaseCursor {
    /// A walk at its start, writing `protocol`.
    ///
    /// # Examples
    ///
    /// See the example on [`Receiver::chase_paced`].
    #[must_use]
    pub const fn new(protocol: Protocol) -> Self {
        Self {
            stage: Stage::Dls,
            place: 0,
            protocol,
            group: None,
            base: channel_voice::ChaseCursor::new(protocol),
            sending: None,
            mark: None,
            payload: Payload::new(),
            unselected: true,
        }
    }

    /// Returns this cursor writing its packets on `group`, for a target that listens on another
    /// Group than this receiver. The record then reads by that Group too.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_universal_sysex::receiver::ChaseCursor;
    ///
    /// let cursor = ChaseCursor::default();
    /// assert_ne!(cursor.with_group(Group::MAX), cursor);
    /// ```
    #[must_use]
    pub const fn with_group(mut self, group: Group) -> Self {
        self.group = Some(group);
        self.base = self.base.with_group(group);
        self
    }

    /// Returns this cursor leaving out the tuning programs no channel selects, which the walk
    /// writes last: for a layer that writes more after this walk, and ends with a walk that
    /// has them.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::receiver::ChaseCursor;
    ///
    /// let cursor = ChaseCursor::default();
    /// assert_ne!(cursor.without_unselected_tuning(), cursor);
    /// ```
    #[must_use]
    pub const fn without_unselected_tuning(mut self) -> Self {
        self.unselected = false;
        self
    }

    fn advance(&mut self) {
        self.stage = self.stage.after();
        self.place = 0;
    }

    fn keep(&mut self, addressed: &Addressed) {
        self.payload = addressed.payload();
        self.sending = Some(Sending::Payload(0));
    }

    /// The next packet of `sending`, and whether it is its last.
    fn packet(&self, sending: Sending, group: Group) -> Option<(Ump, bool)> {
        match sending {
            Sending::Payload(index) => {
                let payload = sysex7::Payload::from(self.payload.as_slice());
                let mut packets = sysex7::Packets::from_payload(group, payload);
                let count = packets.len();
                let index = usize::from(index);
                Some((packets.nth(index)?, index + 1 == count))
            }
            Sending::Voice {
                channel,
                voice,
                part,
            } => {
                let address = Address { group, channel };
                let message = Message::Midi2ChannelVoice(address, voice);
                if self.protocol == Protocol::Midi2 {
                    return (part == 0).then(|| (message.into(), true));
                }
                let mut packets = message.to_midi1_soundfont(Translation::Default).ok()?;
                let count = packets.len();
                let part = usize::from(part);
                Some((packets.nth(part)?.into(), part + 1 == count))
            }
        }
    }
}

impl Default for ChaseCursor {
    /// A MIDI 2.0 walk at its start.
    fn default() -> Self {
        Self::new(Protocol::Midi2)
    }
}

/// Writes the next packet of the Universal or channel voice message `cursor` is part way
/// through, if it has one, and has the record read it.
fn write_packet<R: ChaseRecord>(
    group: Group,
    record: &mut R,
    cursor: &mut ChaseCursor,
    emit: &mut dyn FnMut(Ump) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let Some(sending) = cursor.sending else {
        return ControlFlow::Continue(());
    };
    let Some((packet, last)) = cursor.packet(sending, group) else {
        cursor.sending = None;
        return ControlFlow::Continue(());
    };
    // What a walk sends is counted by its mark, once all of it is out: see `keep_sent`.
    let had = *record.channel_voice().put_backs();
    let mark = cursor.mark;
    keep_sent(record, cursor, sending, packet, last);
    record.record_put_backs(had);
    if last && let Some((kind, count)) = mark {
        cursor.mark = None;
        let mut had = *record.channel_voice().put_backs();
        had.set_count(kind, count);
        record.record_put_backs(had);
    }
    emit(packet)
}

/// Has the record read `packet`, and the whole message with its last.
fn keep_sent<R: ChaseRecord>(
    record: &mut R,
    cursor: &mut ChaseCursor,
    sending: Sending,
    packet: Ump,
    last: bool,
) {
    match sending {
        Sending::Payload(index) => {
            cursor.sending = (!last).then_some(Sending::Payload(index.saturating_add(1)));
            if last && let Read::Universal(sent) = universal::read(cursor.payload.as_slice()) {
                record.record_sent_universal(&sent);
            }
        }
        Sending::Voice {
            channel,
            voice,
            part,
        } => {
            // The record of a MIDI 1.0 target reads each packet as the target does.
            if let Ok(Message::Midi1ChannelVoice(_, sent)) = packet.decode()
                && let Some(read) = record.translate(channel, sent)
            {
                record.record_sent(channel, read);
            }
            if last {
                record.record_sent(channel, voice);
            }
            cursor.sending = (!last).then_some(Sending::Voice {
                channel,
                voice,
                part: part.saturating_add(1),
            });
        }
    }
}

/// The stages of the walk, in the order they are written: each may move what a later one
/// compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Stage {
    /// DLS On writes the values of DLS 2.2 section 1.11 into every channel.
    Dls,
    /// The tuning programs a channel selects, before any selection of them.
    Tuning,
    Master,
    ScaleOctave,
    /// What a controller to be routed had on its own job: after the route it is out of reach.
    Unrouted,
    /// Routing returns the controller routed before to its start.
    Routes,
    Channels,
    Positions,
    /// A Program Change ends a channel's key values.
    Keys,
    Mip,
    /// The other tuning programs, which no note waits for.
    UnselectedTuning,
    End,
}

impl Stage {
    fn after(self) -> Self {
        match self {
            Self::Dls => Self::Tuning,
            Self::Tuning => Self::Master,
            Self::Master => Self::ScaleOctave,
            Self::ScaleOctave => Self::Unrouted,
            Self::Unrouted => Self::Routes,
            Self::Routes => Self::Channels,
            Self::Channels => Self::Positions,
            Self::Positions => Self::Keys,
            Self::Keys => Self::Mip,
            Self::Mip => Self::UnselectedTuning,
            Self::UnselectedTuning | Self::End => Self::End,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Sending {
    /// The index of the next packet of the cursor's payload.
    Payload(u8),
    Voice {
        channel: MidiChannel,
        voice: ChannelVoice,
        part: u8,
    },
}

enum Next {
    /// To all devices.
    Universal(Universal),
    Addressed(Addressed),
    Voice(MidiChannel, ChannelVoice),
}

/// What the walk brings a target to: what a receiver keeps for a chase, or with `None` the
/// start of the configuration.
struct Source<'a, Id>(Option<Kept<'a, Id>>);

struct Kept<'a, Id> {
    receiver: &'a Receiver<Id>,
    store: &'a Store,
    master: Master,
    master_stated: MasterSettings,
    told: Told,
    keys: &'a ValuePool,
    dls: Dls,
    mip: Option<MipTable>,
}

impl<Id> Clone for Source<'_, Id> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Id> Copy for Source<'_, Id> {}

impl<Id> Clone for Kept<'_, Id> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Id> Copy for Kept<'_, Id> {}

impl<'a, Id: Copy + Eq + core::hash::Hash> Source<'a, Id> {
    fn new(receiver: &'a Receiver<Id>) -> Self {
        // Every field is named, so that one a chase is to write does not compile until it is
        // read here, or said here to be none of a chase's.
        let Receiver {
            // The caller's.
            config: _,
            // Chased by its own walk.
            channel_voice: _,
            store,
            master,
            master_stated,
            told,
            // The channels tuned and in equal temperament follow from the selections and the
            // resets, which are sent; a layer above brings back a temperament a reset left.
            tuned: _,
            equal_tempered: _,
            // Read by `routing`.
            routes: _,
            routed: _,
            // What the routed controllers make of pitch, which their positions bring.
            routed_pitch: _,
            keys,
            keyed: _,
            refused_key_values: _,
            dls,
            mip,
            app_lists: _,
            // Notes and what was reported, which no chase writes.
            sounding: _,
            out: _,
            given: _,
            changes: _,
        } = receiver;
        Self(Some(Kept {
            receiver,
            store,
            master: *master,
            master_stated: *master_stated,
            told: *told,
            keys,
            dls: *dls,
            mip: *mip,
        }))
    }

    fn routing(self, channel: MidiChannel) -> Routing {
        self.0.map_or_else(Routing::default, |source| {
            source.receiver.controller_destinations(channel)
        })
    }
}

fn skipped(channels: Set<MidiChannel>, channel: u32) -> bool {
    u8::try_from(channel)
        .ok()
        .and_then(MidiChannel::new)
        .is_some_and(|channel| channels.contains(channel))
}

fn non_real_time(message: NonRealTime) -> Next {
    let message = universal::NonRealTime::MidiTuningStandard(message);
    Next::Universal(Universal::NonRealTime(message))
}

fn next_dls<Id: Copy + Eq + core::hash::Hash>(
    source: Source<'_, Id>,
    record: &Receiver<u8>,
    place: u32,
) -> Option<Next> {
    let dls = source.0.map_or(Dls::Off, |source| source.dls);
    // Said by the source and never to a target that may stand anywhere.
    let untold = |of: fn(&Told) -> bool| {
        record.channel_voice.has_unknown_start()
            && source.0.is_some_and(|source| of(&source.told))
            && !of(&record.told)
    };
    let message = match (place, dls, record.dls) {
        (1, Dls::On { .. }, Dls::Off) => dls::Message::On,
        (1, Dls::Off, Dls::On { .. }) => dls::Message::Off,
        (1, Dls::Off, Dls::Off) if untold(|told| told.dls) => dls::Message::Off,
        (
            2,
            Dls::On { static_priority },
            Dls::On {
                static_priority: was,
            },
        ) if static_priority != was || untold(|told| told.voice_allocation) => {
            if static_priority {
                dls::Message::VoiceAllocationOn
            } else {
                dls::Message::VoiceAllocationOff
            }
        }
        _ => return None,
    };
    let message = universal::NonRealTime::Dls(message);
    Some(Next::Universal(Universal::NonRealTime(message)))
}

/// What a word of a table plays: a "no change" word plays equal temperament.
fn played(table: &KeyTable, key: NoteNumber) -> FrequencyData {
    let word = table.get(key);
    if word.is_no_change() {
        FrequencyData::equal_tempered(key)
    } else {
        word
    }
}

fn next_tuning<Id: Copy + Eq + core::hash::Hash>(
    source: Source<'_, Id>,
    record: &Receiver<u8>,
    bank: U7,
    program: U7,
) -> Option<Next> {
    let equal = KeyTable::equal_temperament();
    let stored = |of: &Store| of.is_stored(bank, program);
    if !source.0.is_some_and(|source| stored(source.store)) && !stored(&record.store) {
        return None;
    }
    let (table, name) = match source.0 {
        Some(source) => (
            source.store.table(bank, program)?,
            source.store.name(bank, program)?,
        ),
        None => (&equal, Name::BLANK),
    };
    let kept = record.store.table(bank, program)?;
    let named = record.store.name(bank, program)? != name;
    // A program the source stored and such a target was never sent is written whole, whatever
    // the record, which has not heard of it, compares equal to.
    let unsaid = record.channel_voice.has_unknown_start()
        && source.0.is_some_and(|source| stored(source.store))
        && !stored(&record.store);
    if !named && !unsaid && table == kept {
        return None;
    }
    let keys = || (0..128).filter_map(NoteNumber::new);
    let differs = |&key: &NoteNumber| played(table, key) != played(kept, key);
    let differing = keys().filter(differs).count();
    if !named && !unsaid && differing == 0 {
        return None;
    }
    let message = if !named && !unsaid && differing <= MOST_CHANGES {
        let mut changes = KeyChanges::new();
        for key in keys().filter(differs) {
            let change = KeyChange {
                key,
                frequency: played(table, key),
            };
            // Under the list's 127.
            if changes.push_within_capacity(change).is_err() {
                break;
            }
        }
        NonRealTime::SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank {
            bank,
            program,
            changes,
        })
    } else {
        let mut words = *table;
        for key in keys() {
            words.set(key, played(table, key));
        }
        NonRealTime::KeyBasedTuningDump {
            bank,
            program,
            name,
            table: words,
        }
    };
    Some(non_real_time(message))
}

fn next_scale_octave<Id: Copy + Eq + core::hash::Hash>(
    source: Source<'_, Id>,
    record: &Receiver<u8>,
    place: u32,
) -> Option<Next> {
    let channel = u8::try_from(place).ok().and_then(MidiChannel::new)?;
    let wanted = |channel| {
        source.0.map_or([Semitones::new(0.0); 12], |source| {
            scale_octave(source.store, channel)
        })
    };
    let tuning = wanted(channel);
    // Whether the source said the channel's offsets and such a target never was sent them.
    let untold = |channel| {
        record.channel_voice.has_unknown_start()
            && source
                .0
                .is_some_and(|source| source.told.scale_octave.contains(channel))
            && !record.told.scale_octave.contains(channel)
    };
    let lacks = |other| scale_octave(&record.store, other) != wanted(other) || untold(other);
    if !lacks(channel) {
        return None;
    }
    // One message for every channel that is to have this tuning and does not.
    let channels: Set<MidiChannel> = MidiChannel::all()
        .filter(|&other| wanted(other) == tuning && lacks(other))
        .collect();
    Some(non_real_time(scale_octave_message(channels, tuning)))
}

fn scale_octave(store: &Store, channel: MidiChannel) -> [Semitones; 12] {
    let mut offsets = [Semitones::new(0.0); 12];
    for (key, offset) in (0..).zip(&mut offsets) {
        if let Some(key) = NoteNumber::new(key) {
            *offset = store.scale_octave_offset(channel, key);
        }
    }
    offsets
}

fn scale_octave_message(channels: Set<MidiChannel>, tuning: [Semitones; 12]) -> NonRealTime {
    match one_byte(tuning) {
        Some(offsets) => NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave { channels, offsets }),
        None => NonRealTime::ScaleOctaveTuning2Byte(ScaleOctave {
            channels,
            offsets: two_byte(tuning),
        }),
    }
}

fn next_position<Id: Copy + Eq + core::hash::Hash>(
    source: Source<'_, Id>,
    record: &Receiver<u8>,
    midi1: bool,
    place: u32,
) -> Option<Next> {
    let channel = u8::try_from(place / 2).ok().and_then(MidiChannel::new)?;
    if !record.routed_channels().contains(channel) {
        return None;
    }
    let wanted = source.routing(channel).control_change?;
    let kept = record.controller_destinations(channel).control_change;
    if place.is_multiple_of(2) {
        // A route that waited for the channel voice state.
        let waits = midi1 && waits(wanted.controller);
        let same = kept.is_some_and(|kept| {
            kept.controller == wanted.controller && kept.ranges == wanted.ranges
        });
        return (waits && !same).then(|| route(channel, wanted.controller, wanted.ranges));
    }
    let kept = kept.filter(|kept| kept.controller == wanted.controller)?;
    let same = if midi1 {
        kept.position.to_u7() == wanted.position.to_u7()
    } else {
        kept.position == wanted.position
    } && !(record.told.unsure_positions.contains(channel)
        // Where the source was only ever at rest there, nothing says where it wants it.
        && source
            .0
            .is_some_and(|source| source.told.position.contains(channel)));
    let controller = ControllerNumber::new(wanted.controller.get())?;
    let message = ChannelVoice::control_change(controller, wanted.position);
    (!same).then_some(Next::Voice(channel, message))
}

/// The value of the controller that the walk is about to route on the channel `place`, where
/// the target, which does not route it yet, has another on its own job.
fn next_unrouted<Id: Copy + Eq + core::hash::Hash>(
    source: Source<'_, Id>,
    record: &Receiver<u8>,
    place: u32,
) -> Option<Next> {
    let channel = u8::try_from(place).ok().and_then(MidiChannel::new)?;
    let source = source.0?;
    let wanted = source
        .receiver
        .controller_destinations(channel)
        .control_change?;
    let controller = ControllerNumber::new(wanted.controller.get())?;
    if record.is_routed_controller(channel, controller) {
        return None;
    }
    let data = DataController::new(controller)?;
    let item = ChannelItem::Controller(data);
    let value = source
        .receiver
        .channel_voice
        .channel(channel)
        .controller(controller);
    let is_moved = source.receiver.channel_voice.moved(channel).contains(item);
    // Told to the source and never to a target that may stand anywhere.
    let untold = record.channel_voice.has_unknown_start()
        && is_moved
        && !record.channel_voice.moved(channel).contains(item);
    let differs = value != record.channel_voice.channel(channel).controller(controller);
    let is_answerable = is_moved || !record.channel_voice.has_unknown_start();
    let message = ChannelVoice::control_change(controller, value);
    (untold || differs && is_answerable).then_some(Next::Voice(channel, message))
}

/// Whether a route of `controller` is made after the channel voice state on MIDI 1.0: Data
/// Entry and the High Resolution Velocity Prefix, which routed are no part of a sequence.
fn waits(controller: setting::ControllerNumber) -> bool {
    [
        ControllerNumber::DATA_ENTRY_MSB,
        ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX,
    ]
    .iter()
    .any(|number| number.get() == controller.get())
}

fn destinations(channel: MidiChannel, source: ControlSource, ranges: Ranges) -> Next {
    let empty = setting::Message::new(source, channel);
    // Six pairs fit any message.
    let message = ranges.destinations().fold(empty, |message, destination| {
        message.with_destination(destination).unwrap_or(message)
    });
    let message = universal::RealTime::ControllerDestinationSetting(message);
    Next::Universal(Universal::RealTime(message))
}

fn route(channel: MidiChannel, controller: setting::ControllerNumber, ranges: Ranges) -> Next {
    destinations(channel, ControlSource::ControlChange(controller), ranges)
}

/// The numbers MIDI 1.0 leaves undefined that CA-022 can route.
const UNDEFINED: [u8; 21] = [
    3, 9, 14, 15, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 85, 86, 87, 89, 90,
];

fn next_keys<Id: Copy + Eq + core::hash::Hash>(
    source: Source<'_, Id>,
    record: &Receiver<u8>,
    place: u32,
) -> Option<Next> {
    let channel = u8::try_from(place / 128).ok().and_then(MidiChannel::new)?;
    let key = u8::try_from(place % 128).ok().and_then(NoteNumber::new)?;
    let empty = key_based::Message::new(channel, key);
    let mut message = empty;
    // A message has room for every controller number, so none is left out.
    let mut add = |control| message = message.with_control(control).unwrap_or(message);
    let wanted = || {
        source
            .0
            .into_iter()
            .flat_map(|s| s.receiver.key_values(channel, key))
    };
    let unsure = record.told.unsure_keys[channel.index()].contains(key);
    for control in wanted() {
        if unsure || record.key_value(channel, key, control.controller) != Some(control.value) {
            add(control);
        }
    }
    for control in record.key_values(channel, key) {
        let value = const { U7::new(0x40).unwrap() };
        if relative(control.controller)
            && control.value != value
            && !wanted().any(|have| have.controller == control.controller)
        {
            add(key_based::Control {
                controller: control.controller,
                value,
            });
        }
    }
    let message = (!message.controls().is_empty())
        .then_some(universal::RealTime::KeyBasedInstrumentControl(message))?;
    Some(Next::Universal(Universal::RealTime(message)))
}

/// Whether `40H` of `controller` is the factory default (CA-023, "\[nn,vv\]"): not of those whose
/// values are absolute, nor of the low part of a pair.
fn relative(controller: key_based::ControllerNumber) -> bool {
    use key_based::ControllerNumber as Number;
    ![Number::PAN, Number::REVERB_SEND, Number::CHORUS_SEND].contains(&controller)
        && !(0x21..=0x3F).contains(&controller.get())
}

fn next_mip<Id: Copy + Eq + core::hash::Hash>(
    source: Source<'_, Id>,
    record: &Receiver<u8>,
) -> Option<Next> {
    let table = match (source.0.and_then(|source| source.mip), record.mip) {
        (Some(wanted), kept) if kept != Some(wanted) => wanted,
        (None, Some(kept)) if kept != mutes_none() => mutes_none(),
        _ => return None,
    };
    let message = universal::RealTime::ScalablePolyphony(table);
    Some(Next::Universal(Universal::RealTime(message)))
}

/// A table under which no channel is muted at any polyphony: each needs one voice in all.
fn mutes_none() -> MipTable {
    MidiChannel::all().fold(MipTable::new(), |table, channel| {
        let pair = ChannelMip {
            channel,
            polyphony: MipValue::MIN,
        };
        // Sixteen channels, each once.
        table.with_pair(pair).unwrap_or(table)
    })
}

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
    /// Writes the messages that bring a fresh receiver of the same configuration to where this
    /// one is: [`chase_paced`](Self::chase_paced) against [`Checkpoint::new`], all at once, on
    /// MIDI 2.0.
    ///
    /// It makes that record, so it allocates what a receiver does: it is for the control side.
    /// There are at most [`Config::chase_messages`](super::Config::chase_messages).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// source.receive(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// let mut packets = 0;
    /// source.chase(|_| packets += 1);
    /// assert_eq!(packets, 1);
    /// ```
    pub fn chase(&self, emit: impl FnMut(Ump)) {
        let mut record = Checkpoint::new(self.config);
        self.write_all(&mut record, false, emit);
    }

    /// Writes the messages that bring this receiver back to the start of its configuration:
    /// [`chase_to_start_paced`](Self::chase_to_start_paced) against its own
    /// [`checkpoint`](Self::checkpoint), all at once, on MIDI 2.0. It does not change this
    /// receiver.
    ///
    /// It makes that checkpoint, so it allocates: it is for the control side.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let mut packets = 0;
    /// receiver.chase_to_start(|_| packets += 1);
    /// assert_eq!(packets, 0);
    /// ```
    pub fn chase_to_start(&self, emit: impl FnMut(Ump)) {
        let mut record = self.checkpoint();
        self.write_all(&mut record, true, emit);
    }

    fn write_all(&self, record: &mut Checkpoint, to_start: bool, mut emit: impl FnMut(Ump)) {
        let mut cursor = ChaseCursor::default();
        // The record has this receiver's room, and the visitor breaks nowhere.
        let _ = self.pace(record, &mut cursor, to_start, &mut |packet| {
            emit(packet);
            ControlFlow::Continue(())
        });
    }

    /// Writes what a target lacks of where this receiver is, from what it was told as `record`
    /// has it, a packet at a time: `emit` takes each and breaks to stop, and the next call with
    /// the same `cursor` goes on. It allocates nothing and locks nothing.
    ///
    /// In this order, since each may move what comes after: the Downloadable Sounds mode, the
    /// tuning programs a channel selects, the Master settings, Scale/Octave Tuning, the
    /// controller routes, the channel voice state
    /// ([`channel_voice::Receiver::chase_paced`](tutti_midi_receiver::Receiver::chase_paced)),
    /// the routed positions, the key values, the MIP table, and the other tuning programs, which
    /// no note waits for. A Universal message of many packets is kept in the cursor, so send no
    /// System Exclusive of your own on that Group between its packets. The record has a message
    /// with its last packet, so before you drop a cursor,
    /// [finish its message](Self::finish_message). Notes that sound at the target are yours:
    /// only the Non-Real Time tuning messages are written, which retune none.
    ///
    /// A value that changes behind the cursor is written by the walk of a new one.
    ///
    /// # What a target cannot be made untold
    ///
    /// - **A tuning program** goes to the source's table. A "no change" word plays equal
    ///   temperament, and is written as that.
    /// - **A Master setting** goes to its default. Which Device ID wrote the Fine and Coarse
    ///   Tuning is not kept.
    /// - **A controller route** that the source does not have is returned by routing, with no
    ///   destinations, the first of the numbers MIDI 1.0 leaves undefined (3, 9, 14, 15, 20 to
    ///   31, 85 to 87, 89, 90) that the source was never told: CA-022 routes one Control Change,
    ///   and routing another returns the one before to its own job. That route stays. If the
    ///   source was told all of them, the target's route stays with no destinations instead,
    ///   and its controller does not do its own job until a reset.
    /// - **A routed controller's own value** is written ahead of its route, for what reads it.
    ///   Where the target routes the controller already, it takes a value as the position, and
    ///   keeps its own.
    /// - **On MIDI 1.0, a target that routes Data Entry** (CC 6) takes no parameter value. A
    ///   route of CC 6 or CC 88 that the source has is made after the channel voice state.
    /// - **A key value** the source lacks is written as `40H`, the factory default, where the
    ///   controller's values are relative to it (CA-023, "\[nn,vv\]"; General MIDI 2 section 4.8
    ///   has Volume so). Pan (10), Reverb Send (91) and Chorus Send (93) are absolute, and
    ///   `21H` to `3FH` are the low part of a pair with no default named: these stay while the
    ///   key's program does.
    /// - **A MIP table** goes to one that gives all sixteen channels one voice, which mutes
    ///   none; that there is a table stays.
    /// - **Parameters, told controller numbers and the program** stay as in the channel voice
    ///   chase.
    /// - **Equal temperament after a reset** is said by no message here.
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
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_ump::stream::Protocol;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use core::ops::ControlFlow;
    /// use tutti_universal_sysex::receiver::{ChaseCursor, Checkpoint};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    ///
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// source.receive(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// let mut told = Checkpoint::new(config);
    /// let mut cursor = ChaseCursor::new(Protocol::Midi1);
    /// let mut packets = 0;
    /// let done = source.chase_paced(&mut told, &mut cursor, |_| {
    ///     packets += 1;
    ///     ControlFlow::Continue(())
    /// })?;
    /// assert_eq!((done, packets), (ControlFlow::Continue(()), 1));
    /// # Ok::<(), tutti_universal_sysex::receiver::CapacityMismatch>(())
    /// ```
    pub fn chase_paced<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record)?;
        if self
            .chase_put_backs_paced(record, u32::MAX, cursor, &mut emit)?
            .is_break()
        {
            return Ok(ControlFlow::Break(()));
        }
        self.pace(record, cursor, false, &mut emit)
    }

    /// Writes what put values back since the record of the target last took it, of the kinds
    /// that came before `before`: a DLS On, and the channel voice receiver's
    /// ([`channel_voice::Receiver::chase_put_backs_paced`](tutti_midi_receiver::Receiver::chase_put_backs_paced)),
    /// in the order they came. It is what [`chase_paced`](Self::chase_paced) writes first. A
    /// layer above with kinds of its own calls it ahead of each of them.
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
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::dls;
    /// # use tutti_universal_sysex::receiver::{ChaseCursor, Checkpoint, Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # use tutti_universal_sysex::universal::{NonRealTime, Universal};
    /// # use tutti_universal_sysex::{Addressed, Recipient};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// source.receive_universal(Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::NonRealTime(NonRealTime::Dls(dls::Message::On)),
    /// });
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
    /// # Ok::<(), tutti_universal_sysex::receiver::CapacityMismatch>(())
    /// ```
    pub fn chase_put_backs_paced<R: ChaseRecord>(
        &self,
        record: &mut R,
        before: u32,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record)?;
        let group = cursor.group.unwrap_or_else(|| self.channel_voice.group());
        record.set_group(group);
        loop {
            if cursor.sending.is_some() {
                // A message of the walk is the walk's to finish.
                if cursor.mark.is_none() {
                    return Ok(ControlFlow::Continue(()));
                }
                if write_packet(group, record, cursor, &mut emit).is_break() {
                    return Ok(ControlFlow::Break(()));
                }
                continue;
            }
            let channels = record.universal_receiver().channel_voice_receiver();
            let own = if channels.has_unknown_start() {
                let is_mine = |kind| kind == PutBack::DownloadableSounds;
                let had = channels.put_backs();
                self.channel_voice
                    .put_backs()
                    .next_due(had, before, is_mine)
            } else {
                None
            };
            let bound = own.map_or(before, |(_, last)| last);
            let flow = self.channel_voice.chase_put_backs_paced(
                record,
                bound,
                &mut cursor.base,
                &mut emit,
            )?;
            if flow.is_break() {
                return Ok(flow);
            }
            let Some((kind, _)) = own else {
                return Ok(ControlFlow::Continue(()));
            };
            let on = universal::NonRealTime::Dls(dls::Message::On);
            cursor.mark = Some((kind, self.channel_voice.put_backs().count(kind)));
            cursor.keep(&Addressed {
                device_id: Recipient::AllCall,
                message: Universal::NonRealTime(on),
            });
        }
    }

    /// Writes the rest of the message `cursor` is part way through, a System Exclusive one
    /// among them, and nothing more: `emit` takes each packet and breaks to stop, and the next
    /// call goes on. It writes nothing where the cursor is between two messages. The record
    /// has the message once its last packet is written.
    ///
    /// Call it before you drop a cursor, whose walk you will not finish.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] if `record` has other room than this receiver. Nothing is written.
    pub fn finish_message<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record)?;
        let group = cursor.group.unwrap_or_else(|| self.channel_voice.group());
        record.set_group(group);
        while cursor.sending.is_some() {
            if write_packet(group, record, cursor, &mut emit).is_break() {
                return Ok(ControlFlow::Break(()));
            }
        }
        // The channel voice walk keeps its own.
        Ok(self
            .channel_voice
            .finish_message(record, &mut cursor.base, emit)?)
    }

    /// Writes what brings a target, from what it was told as `record` has it, back to the start
    /// of this receiver's configuration: equal temperament with no names, the default Master
    /// settings, no route, no key value, DLS off and no table, and the channel voice start
    /// ([`channel_voice::Receiver::chase_to_start_paced`](tutti_midi_receiver::Receiver::chase_to_start_paced)).
    /// It is paced as [`chase_paced`](Self::chase_paced) is, and what stays is what stays
    /// there, the source being one that was told nothing.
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
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use core::ops::ControlFlow;
    /// use tutti_universal_sysex::receiver::ChaseCursor;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let mut told = receiver.checkpoint();
    /// receiver.chase_to_start_paced(&mut told, &mut ChaseCursor::default(), |_| {
    ///     ControlFlow::Continue(())
    /// })?;
    /// # Ok::<(), tutti_universal_sysex::receiver::CapacityMismatch>(())
    /// ```
    pub fn chase_to_start_paced<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record)?;
        self.pace(record, cursor, true, &mut emit)
    }

    /// Lifts each pedal and switch the target of `record` has down
    /// ([`channel_voice::Receiver::lift_switches`](tutti_midi_receiver::Receiver::lift_switches)).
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
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use core::ops::ControlFlow;
    /// use tutti_universal_sysex::receiver::ChaseCursor;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let mut told = receiver.checkpoint();
    /// receiver.lift_switches(&mut told, &ChaseCursor::default(), |_| ControlFlow::Continue(()))?;
    /// # Ok::<(), tutti_universal_sysex::receiver::CapacityMismatch>(())
    /// ```
    pub fn lift_switches<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &ChaseCursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        self.check_record(record)?;
        Ok(self
            .channel_voice
            .lift_switches(record, &cursor.base, emit)?)
    }

    /// Whether `record` has this receiver's room, which each paced call asks before it writes.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`] with the first room that differs.
    pub fn check_record<R: ChaseRecord>(&self, record: &R) -> Result<(), CapacityMismatch> {
        let record = record.universal_receiver();
        self.channel_voice.check_record(&record.channel_voice)?;
        if self.store.capacity() != record.store.capacity() {
            return Err(CapacityMismatch::Tuning {
                checkpoint: record.store.capacity(),
                receiver: self.store.capacity(),
            });
        }
        if self.config.key_values != record.config.key_values {
            return Err(CapacityMismatch::KeyValues {
                checkpoint: record.config.key_values,
                receiver: self.config.key_values,
            });
        }
        Ok(())
    }

    fn pace<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        to_start: bool,
        emit: &mut dyn FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, CapacityMismatch> {
        let group = cursor.group.unwrap_or_else(|| self.channel_voice.group());
        record.set_group(group);
        loop {
            if cursor.sending.is_some() {
                if write_packet(group, record, cursor, emit).is_break() {
                    return Ok(ControlFlow::Break(()));
                }
                continue;
            }
            if cursor.stage == Stage::Channels {
                let base = &mut cursor.base;
                let flow = if to_start {
                    self.channel_voice
                        .chase_to_start_paced(record, base, &mut *emit)?
                } else {
                    self.channel_voice.chase_paced(record, base, &mut *emit)?
                };
                if flow.is_break() {
                    return Ok(flow);
                }
                cursor.advance();
                continue;
            }
            let source = if to_start {
                Source(None)
            } else {
                Source::new(self)
            };
            let unrouted = MidiChannel::all()
                .filter(|&channel| record.skips_routing(channel))
                .collect();
            match self.next(source, record.universal_receiver(), unrouted, cursor) {
                Some(Next::Universal(message)) => {
                    let addressed = Addressed {
                        device_id: Recipient::AllCall,
                        message,
                    };
                    cursor.keep(&addressed);
                }
                Some(Next::Addressed(addressed)) => cursor.keep(&addressed),
                Some(Next::Voice(channel, _)) if record.skips_channel(channel) => {}
                Some(Next::Voice(channel, voice)) => {
                    cursor.sending = Some(Sending::Voice {
                        channel,
                        voice,
                        part: 0,
                    });
                }
                None if cursor.stage == Stage::End => {
                    if !to_start {
                        let mut had = *record.channel_voice().put_backs();
                        had.set_counts(self.channel_voice.put_backs());
                        record.record_put_backs(had);
                    }
                    return Ok(ControlFlow::Continue(()));
                }
                None => cursor.advance(),
            }
        }
    }

    fn tuning_places(&self) -> u32 {
        let capacity = self.store.capacity();
        u32::from(capacity.banks().get()) * u32::from(capacity.programs().get())
    }

    /// The bank and program of a tuning stage's `place`.
    fn tuning_at(&self, record: &Receiver<u8>, place: u32) -> Option<(U7, U7)> {
        let programs = u32::from(record.store.capacity().programs().get());
        let bank = u8::try_from(place / programs).ok().and_then(U7::new)?;
        let program = u8::try_from(place % programs).ok().and_then(U7::new)?;
        Some((bank, program))
    }

    /// The tuning program `channel` selects where the walk ends: as this receiver has it, or
    /// at its start.
    fn selection(&self, channel: MidiChannel, to_start: bool) -> (U7, U7) {
        let settings = if to_start {
            self.channel_voice.start(channel)
        } else {
            self.channel_voice.channel(channel)
        };
        (settings.tuning_bank(), settings.tuning_program())
    }

    /// The next message of the cursor's stage, at its place or after.
    fn next(
        &self,
        source: Source<'_, Id>,
        record: &Receiver<u8>,
        unrouted: Set<MidiChannel>,
        cursor: &mut ChaseCursor,
    ) -> Option<Next> {
        let midi1 = cursor.protocol == Protocol::Midi1;
        let places = match cursor.stage {
            Stage::Dls => 3,
            // By channel, and the others by place: the store's room may be many times what
            // is selected.
            Stage::Tuning => 16,
            Stage::UnselectedTuning if cursor.unselected => self.tuning_places(),
            Stage::UnselectedTuning => 0,
            Stage::Master => 6,
            Stage::ScaleOctave => 16,
            Stage::Unrouted => 16,
            Stage::Routes => 16 * 3,
            Stage::Positions => 16 * 2,
            Stage::Keys => 16 * 128,
            Stage::Mip => 1,
            Stage::Channels | Stage::End => 0,
        };
        while cursor.place < places {
            let place = cursor.place;
            cursor.place += 1;
            // A channel neither end has a key value on is passed whole.
            if cursor.stage == Stage::Keys && place.is_multiple_of(128) {
                let channel = place as usize..place as usize + 128;
                let none = |of: &ValuePool| of.is_empty_in(channel.clone());
                if source.0.is_none_or(|source| none(source.keys)) && none(&record.keys) {
                    cursor.place = place + 128;
                    continue;
                }
            }
            let found = match cursor.stage {
                Stage::Dls => next_dls(source, record, place),
                Stage::Tuning => u8::try_from(place)
                    .ok()
                    .and_then(MidiChannel::new)
                    .map(|channel| self.selection(channel, source.0.is_none()))
                    .and_then(|(bank, program)| next_tuning(source, record, bank, program)),
                Stage::UnselectedTuning => self
                    .tuning_at(record, place)
                    // Whether it is stored is asked first: most places hold nothing.
                    .filter(|&(bank, program)| {
                        let stored = |of: &Store| of.is_stored(bank, program);
                        source.0.is_some_and(|source| stored(source.store)) || stored(&record.store)
                    })
                    .filter(|&at| {
                        let to_start = source.0.is_none();
                        MidiChannel::all().all(|channel| self.selection(channel, to_start) != at)
                    })
                    .and_then(|(bank, program)| next_tuning(source, record, bank, program)),
                Stage::Master => self.next_master(source, record, place),
                Stage::ScaleOctave => next_scale_octave(source, record, place),
                // The poly pressure routing, `place % 3 == 1`, is every channel's.
                Stage::Routes if place % 3 != 1 && skipped(unrouted, place / 3) => None,
                Stage::Positions if skipped(unrouted, place / 2) => None,
                Stage::Unrouted if skipped(unrouted, place) => None,
                Stage::Unrouted => next_unrouted(source, record, place),
                Stage::Routes => self.next_route(source, record, midi1, place),
                Stage::Positions => next_position(source, record, midi1, place),
                Stage::Keys => next_keys(source, record, place),
                Stage::Mip => next_mip(source, record),
                Stage::Channels | Stage::End => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    /// Writes the message that gives a fresh receiver `program` of `bank` as it is here, if it
    /// does not have it so: at most [`TUNING_DUMP_PACKETS`] packets.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{U7, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// // A program nothing was stored into is as a fresh receiver has it.
    /// receiver.chase_tuning_program(U7::MIN, U7::MIN, |_| panic!("a message"));
    /// ```
    pub fn chase_tuning_program(&self, bank: U7, program: U7, emit: impl FnMut(Ump)) {
        let store = &self.store;
        let (Some(table), Some(name)) = (store.table(bank, program), store.name(bank, program))
        else {
            return;
        };
        let mut changed = [false; 128];
        for (key, changed) in (0..).zip(&mut changed) {
            if let Some(key) = NoteNumber::new(key) {
                *changed = store.program_offset(bank, program, key) != Semitones::new(0.0);
            }
        }
        let name = (name != Name::BLANK).then_some(name);
        if name.is_none() && !changed.contains(&true) {
            return;
        }
        let keys =
            (0..).zip(&changed).filter_map(
                |(key, &changed)| {
                    if changed { NoteNumber::new(key) } else { None }
                },
            );
        self.chase_tuning_keys(bank, program, name, keys, table, emit);
    }

    /// Writes the words of `keys` of `table` into `program` of `bank`: as a dump with `name`, or
    /// when there is none as whichever of a Single Note Tuning Change and a dump with a blank
    /// name is shorter. A dump carries every key of `table`.
    ///
    /// # Examples
    ///
    /// Naming one key takes a short message:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{U7, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_universal_sysex::tuning::KeyTable;
    ///
    /// let key = NoteNumber::new(60).unwrap();
    /// let table = KeyTable::equal_temperament();
    /// let mut packets = 0;
    /// receiver.chase_tuning_keys(U7::MIN, U7::MIN, None, [key].into_iter(), &table, |_| {
    ///     packets += 1;
    /// });
    /// assert_eq!(packets, 2);
    /// ```
    pub fn chase_tuning_keys(
        &self,
        bank: U7,
        program: U7,
        name: Option<Name>,
        keys: impl Iterator<Item = NoteNumber> + Clone,
        table: &KeyTable,
        mut emit: impl FnMut(Ump),
    ) {
        if name.is_none() && keys.clone().count() <= MOST_CHANGES {
            let mut changes = KeyChanges::new();
            for key in keys {
                let change = KeyChange {
                    key,
                    frequency: table.get(key),
                };
                // Under the list's 127.
                if changes.push_within_capacity(change).is_err() {
                    break;
                }
            }
            let change = SingleNoteTuningChangeBank {
                bank,
                program,
                changes,
            };
            let message = NonRealTime::SingleNoteTuningChangeWithBank(change);
            self.chase_tuning_message(message, &mut emit);
        } else {
            let message = NonRealTime::KeyBasedTuningDump {
                bank,
                program,
                name: name.unwrap_or(Name::BLANK),
                table: *table,
            };
            self.chase_tuning_message(message, &mut emit);
        }
    }

    /// Writes each Channel's Scale/Octave offsets that are not zero, one message for the
    /// Channels of one tuning: at most [`SCALE_OCTAVE_PACKETS`] packets each.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// receiver.chase_scale_octaves(|_| panic!("a message"));
    /// ```
    pub fn chase_scale_octaves(&self, mut emit: impl FnMut(Ump)) {
        let offsets = |channel| scale_octave(&self.store, channel);
        let mut written = Set::<MidiChannel>::EMPTY;
        for channel in MidiChannel::all() {
            let tuning = offsets(channel);
            if written.contains(channel) || tuning == [Semitones::new(0.0); 12] {
                continue;
            }
            let channels: Set<MidiChannel> = MidiChannel::all()
                .filter(|&other| offsets(other) == tuning)
                .collect();
            written = written.union(channels);
            self.chase_tuning_message(scale_octave_message(channels, tuning), &mut emit);
        }
    }

    fn chase_tuning_message(&self, message: NonRealTime, emit: &mut impl FnMut(Ump)) {
        let message = universal::NonRealTime::MidiTuningStandard(message);
        self.chase_universal(Universal::NonRealTime(message), emit);
    }

    fn next_master(
        &self,
        source: Source<'_, Id>,
        record: &Receiver<u8>,
        place: u32,
    ) -> Option<Next> {
        let wanted = source.0.map_or_else(Master::new, |source| source.master);
        let kept = record.master;
        let mut one = MasterSettings::default();
        // What the source was told and a target that may stand anywhere never was.
        let untold = |of: fn(&MasterSettings) -> bool| {
            record.channel_voice.has_unknown_start()
                && source.0.is_some_and(|source| of(&source.master_stated))
                && !of(&record.master_stated)
        };
        let (differs, setting) = match place {
            0 | 1 => {
                let slot = usize::from(place == 1);
                let untold = untold(if slot == 0 {
                    |of| of.volume[0]
                } else {
                    |of| of.volume[1]
                });
                (
                    untold || wanted.volumes()[slot] != kept.volumes()[slot],
                    &mut one.volume[slot],
                )
            }
            2 | 3 => {
                let slot = usize::from(place == 3);
                let untold = untold(if slot == 0 {
                    |of| of.balance[0]
                } else {
                    |of| of.balance[1]
                });
                (
                    untold || wanted.balances()[slot] != kept.balances()[slot],
                    &mut one.balance[slot],
                )
            }
            4 => (
                untold(|of| of.fine) || wanted.fine_tuning() != kept.fine_tuning(),
                &mut one.fine,
            ),
            _ => (
                untold(|of| of.coarse) || wanted.coarse_tuning() != kept.coarse_tuning(),
                &mut one.coarse,
            ),
        };
        if !differs {
            return None;
        }
        *setting = true;
        let message = wanted.messages(one, self.config.device).next();
        message.map(Next::Addressed)
    }

    fn next_route(
        &self,
        source: Source<'_, Id>,
        record: &Receiver<u8>,
        midi1: bool,
        place: u32,
    ) -> Option<Next> {
        let channel = u8::try_from(place / 3).ok().and_then(MidiChannel::new)?;
        if !record.routed_channels().contains(channel) {
            return None;
        }
        let wanted = source.routing(channel);
        let kept = record.controller_destinations(channel);
        let control = wanted.control_change;
        // Said by the source and never to a target that may stand anywhere.
        let untold = |of: fn(&Told) -> Set<MidiChannel>| {
            record.channel_voice.has_unknown_start()
                && source
                    .0
                    .is_some_and(|source| of(&source.told).contains(channel))
                && !of(&record.told).contains(channel)
        };
        let channel_pressure = untold(|told| told.channel_pressure);
        let poly_pressure = untold(|told| told.poly_pressure);
        match place % 3 {
            0 => {
                (wanted.channel_pressure != kept.channel_pressure || channel_pressure).then(|| {
                    let source = ControlSource::ChannelPressure;
                    destinations(channel, source, wanted.channel_pressure)
                })
            }
            1 => (wanted.poly_pressure != kept.poly_pressure || poly_pressure).then(|| {
                let source = ControlSource::PolyKeyPressure;
                destinations(channel, source, wanted.poly_pressure)
            }),
            _ => match (control, kept.control_change) {
                (Some(control), kept) => {
                    let same = kept.is_some_and(|kept| {
                        kept.controller == control.controller && kept.ranges == control.ranges
                    }) && !record.told.unsure_routes.contains(channel);
                    // A route that waits still lifts the one the target has.
                    if midi1 && waits(control.controller) {
                        let other = kept.filter(|kept| kept.controller != control.controller)?;
                        return self.unrouted(source, channel, other);
                    }
                    (!same).then(|| route(channel, control.controller, control.ranges))
                }
                (None, Some(kept)) => self.unrouted(source, channel, kept),
                (None, None) => None,
            },
        }
    }

    /// What returns the target's routed controller to its own job: a route, with no
    /// destinations, of a number nobody uses.
    fn unrouted(
        &self,
        source: Source<'_, Id>,
        channel: MidiChannel,
        kept: ControlChange,
    ) -> Option<Next> {
        let free = |number: &ControllerNumber| {
            DataController::new(*number).is_some_and(|data| {
                source.0.is_none_or(|source| {
                    let moved = source.receiver.channel_voice.moved(channel);
                    !moved.contains(ChannelItem::Controller(data))
                })
            })
        };
        let spare = UNDEFINED
            .iter()
            .filter_map(|&number| ControllerNumber::new(number))
            .find(free)
            .and_then(|number| setting::ControllerNumber::new(number.get()));
        let number = spare.unwrap_or(kept.controller);
        let returned = kept.controller == number && kept.ranges == Ranges::default();
        // Another spare than the first is as good, while the source was never told it.
        let unused = kept.ranges == Ranges::default()
            && UNDEFINED.contains(&kept.controller.get())
            && ControllerNumber::new(kept.controller.get()).is_some_and(|number| free(&number));
        (!returned && !unused).then(|| route(channel, number, Ranges::default()))
    }

    fn chase_universal(&self, message: Universal, emit: &mut impl FnMut(Ump)) {
        let addressed = Addressed {
            device_id: Recipient::AllCall,
            message,
        };
        let payload = addressed.payload();
        let payload = sysex7::Payload::from(payload.as_slice());
        sysex7::Packets::from_payload(self.channel_voice.group(), payload).for_each(emit);
    }
}
