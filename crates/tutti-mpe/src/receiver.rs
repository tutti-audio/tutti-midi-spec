//! A receiver of the notes of MPE zones: which Channels and notes each message reaches, and the
//! pitch, pressure and timbre of every note.
//!
//! [`Receiver`] is one UMP Group's sixteen Channels. It reads MIDI 2.0 Channel Voice messages
//! ([`receive`](Receiver::receive)), and MIDI 1.0 ones through
//! [`translate`](Receiver::translate). It owns no voice, starts no thread, takes no time and
//! never waits. A note is known by the caller's id, as in
//! [`per_note::PerNoteState`](tutti_ump::per_note::PerNoteState), and what happens to a note is
//! reported with that module's [`NoteEvent`]s and [`NoteControl`]s.
//!
//! The zones and the rules of their specification are a [`Layout`]: [`Zones`](crate::Zones) is
//! MPE 1.1 (M1-100), which an MPE Configuration Message also sets, and the MIDI-CI MPE Profile
//! (M2-120) is implemented on its zone set by the `tutti-midi-ci-profiles` crate.
//!
//! # What a note gets
//!
//! - **Pitch** is its Note Number (or its Attribute Pitch), plus the Pitch Bend of its Member
//!   Channel, plus the Pitch Bend of the Manager Channel, each over its own Pitch Bend
//!   Sensitivity (M1-100 Appendix C).
//! - **Pressure** is the greater of the Member Channel's and the Manager Channel's Channel
//!   Pressure, and **timbre** (Control Change 74) is the Member Channel's offset by the Manager
//!   Channel's distance from the centre, stopping at either end. The specifications ask for a
//!   meaningful combination and leave which to the manufacturer (M1-100 Appendix D).
//! - **A routed CC 74** ([`route_timbre`](Receiver::route_timbre)) is not the third dimension:
//!   the timbre stays where it was, and what CC 74 says is the
//!   [routed position](Receiver::routed_position) of each note, combined as timbre is.
//! - After its Note Off a note keeps the Member Channel's values as they were and goes on
//!   following the Manager Channel's (M1-100 sections 2.2.6 to 2.2.8).
//!
//! A value that no [`NoteEvent::Control`] has given a note is the neutral one: the pitch of its
//! key, no pressure and a timbre of [`ControlValue::CENTER`].
//!
//! Everything else in a zone (pedals, Program Change, tuning, other controllers) is not read
//! here: [`Received::scope`] says which notes it reaches, or that the zone ignores it. The
//! `tutti-general-midi` crate's `mpe` receiver joins this one with a receiver of those.
//!
//! # Capacity
//!
//! [`Receiver::new`] sizes it, nothing allocates after that and no call reports more than
//! [`Receiver::max_events`]. A note started when it is full
//! takes the place of the oldest released note, else of the oldest note, which is then told to
//! stop and counted in [`losses`](Receiver::losses).

use alloc::vec::Vec;
use core::num::NonZeroUsize;

use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{DataEntry, DataStep, PitchBendSensitivity, Rpn};
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::midi2::{
    Attribute, BendValue, ChannelVoice, ControlValue, Pitch, RegisteredPerNoteController,
};
use tutti_ump::per_note::{NoteControl, NoteEvent};
use tutti_ump::translation::Translator;
use tutti_ump::{Address, Group, Message, Ump};
use tutti_units::{Bipolar, Losses, RoundFrom, Semitones};

use crate::{Layout, mcm};

/// The notes a message reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    /// The Channel is in no zone: the message is for the notes of the Channel, as without MPE.
    Conventional,
    /// Every note of the zone of this Manager Channel, released or not.
    Zone(MidiChannel),
    /// The notes of this Member Channel, each until its Note Off.
    Member(MidiChannel),
}

/// What the caller is to do with a note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// The note started, or one of its values changed.
    Note(NoteEvent<Id>),
    /// Release the note, as at its Note Off (All Notes Off).
    Release(Id),
    /// Stop the note at once. The receiver has forgotten it.
    Stop(Id),
    /// Return the Channel's controls to their defaults: it entered or left MPE control.
    ResetControls(MidiChannel),
}

/// What a message did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Received<'a, Id> {
    /// The notes the message reaches, or `None` when the zone ignores it.
    pub scope: Option<Scope>,
    /// What it did to the notes and Channels, in order.
    pub events: &'a [Event<Id>],
}

/// The values of one note, its Member Channel's and Manager Channel's combined (see the module
/// docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteExpression {
    /// The pitch the note sounds at, without any Channel Tuning.
    pub pitch: Pitch,
    /// Its pressure.
    pub pressure: ControlValue,
    /// Its third dimension of control, centred at [`ControlValue::CENTER`].
    pub timbre: ControlValue,
}

/// What a channel has been told of the three controls of a note, kept whether or not one plays
/// (M1-100 sections 2.2.6 to 2.2.8).
#[derive(Clone, Copy, Debug)]
struct Controls {
    bend: BendValue,
    pressure: ControlValue,
    timbre: ControlValue,
    /// Where CC 74 is while it is routed away from the timbre, `None` while it is the timbre's.
    routed: Option<ControlValue>,
}

/// The controls of a channel nothing has been sent on.
const NEUTRAL: Controls = Controls {
    bend: BendValue::CENTER,
    pressure: ControlValue::MIN,
    timbre: ControlValue::CENTER,
    routed: None,
};

impl Controls {
    /// Where CC 74 is, whatever it controls.
    fn position(self) -> ControlValue {
        self.routed.unwrap_or(self.timbre)
    }
}

/// A Member Channel's value offset by the Manager Channel's distance from the centre, stopping
/// at either end.
fn offset_from_center(member: ControlValue, manager: ControlValue) -> ControlValue {
    let offset = i64::from(manager.get()) - i64::from(ControlValue::CENTER.get());
    // Two words are less than 2^31 either side of the centre.
    member.saturating_add_signed(i32::try_from(offset).unwrap_or(i32::MAX))
}

/// The Member Channel's part of a note's values, its bend already over its sensitivity.
#[derive(Clone, Copy, Debug)]
struct MemberPart {
    bend: Semitones,
    pressure: ControlValue,
    timbre: ControlValue,
    /// Where CC 74 is, the timbre's unless it is routed.
    position: ControlValue,
}

#[derive(Clone, Copy, Debug)]
struct Note<Id> {
    id: Id,
    channel: MidiChannel,
    key: NoteNumber,
    /// Its Attribute Pitch, else its key's.
    base: Pitch,
    /// The Polyphonic Key Pressure of a note on a Manager Channel.
    key_pressure: ControlValue,
    /// What its Member Channel's part was at its Note Off.
    released: Option<MemberPart>,
}

/// Which values of a note a message changed.
#[derive(Clone, Copy, Debug)]
enum Changed {
    Pitch,
    Pressure,
    Timbre,
}

/// The zones and what the channels were told: all a note's values are read from.
#[derive(Clone, Copy, Debug)]
struct Channels<L> {
    layout: Option<L>,
    controls: [Controls; 16],
}

/// A Pitch Bend over `sensitivity`, linear and no further than the sensitivity either way
/// (M2-120 Appendix C.3).
fn bend_in_semitones(sensitivity: Option<PitchBendSensitivity>, bend: BendValue) -> Semitones {
    sensitivity.map_or(Semitones::new(0.0), |sensitivity| {
        sensitivity.range() * Bipolar::round_from(bend).get()
    })
}

impl<L: Layout> Channels<L> {
    fn controls(&self, channel: MidiChannel) -> Controls {
        self.controls[usize::from(channel.get())]
    }

    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel> {
        self.layout.as_ref()?.manager_of(channel)
    }

    fn bend(&self, channel: MidiChannel) -> Semitones {
        let sensitivity = self
            .layout
            .as_ref()
            .and_then(|layout| layout.pitch_bend_sensitivity(channel));
        bend_in_semitones(sensitivity, self.controls(channel).bend)
    }

    /// A note's Member Channel part: what it was at the Note Off, else what the channel is
    /// told now. A note on the Manager Channel has none but its Key Pressure.
    fn member_part<Id>(&self, note: &Note<Id>) -> MemberPart {
        if let Some(part) = note.released {
            part
        } else if self.manager_of(note.channel) == Some(note.channel) {
            MemberPart {
                bend: Semitones::new(0.0),
                pressure: note.key_pressure,
                timbre: ControlValue::CENTER,
                position: ControlValue::CENTER,
            }
        } else {
            let controls = self.controls(note.channel);
            MemberPart {
                bend: self.bend(note.channel),
                pressure: controls.pressure,
                timbre: controls.timbre,
                position: controls.position(),
            }
        }
    }

    /// The Pitch Bends of a note's Member and Manager Channels together.
    fn pitch_bend<Id>(&self, note: &Note<Id>) -> Semitones {
        let manager = self
            .manager_of(note.channel)
            .map_or(Semitones::new(0.0), |manager| self.bend(manager));
        self.member_part(note).bend + manager
    }

    /// A note's values: its Member Channel's part and its Manager Channel's (see the module
    /// docs).
    fn expression<Id>(&self, note: &Note<Id>) -> NoteExpression {
        let member = self.member_part(note);
        let manager = self
            .manager_of(note.channel)
            .map_or(NEUTRAL, |manager| self.controls(manager));
        NoteExpression {
            pitch: note.base.offset_by(self.pitch_bend(note)),
            pressure: member.pressure.max(manager.pressure),
            timbre: offset_from_center(member.timbre, manager.timbre),
        }
    }

    /// Where CC 74 is for a note, its Member Channel's and its Manager Channel's combined.
    fn position<Id>(&self, note: &Note<Id>) -> ControlValue {
        let manager = self
            .manager_of(note.channel)
            .map_or(NEUTRAL, |manager| self.controls(manager));
        offset_from_center(self.member_part(note).position, manager.position())
    }
}

/// The receiver of one Group's MPE zones, over the caller's note id `Id`. See the module docs.
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_mpe::Zones;
/// use tutti_mpe::receiver::Receiver;
/// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
/// use tutti_ump::Group;
/// use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice};
///
/// let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
/// let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
/// receiver.set_layout(Some(Zones::from_zone(lower.into())));
///
/// let member = MidiChannel::new(1).unwrap();
/// let middle_c = NoteNumber::new(60).unwrap();
/// receiver.start(member, middle_c, Attribute::NoAttributeData, 7);
/// receiver.receive(member, ChannelVoice::PitchBend(BendValue::MAX));
/// let pitch = receiver.expression(7).unwrap().pitch;
/// assert_eq!(pitch.to_semitones().get(), 60.0 + 48.0);
/// assert_eq!(receiver.note_off(member, middle_c), Some(7));
/// receiver.end(7);
/// ```
#[derive(Debug)]
pub struct Receiver<Id, L> {
    group: Group,
    channels: Channels<L>,
    /// Whether the zone of each Manager Channel plays one note on each Member Channel.
    monophonic: [bool; 16],
    /// The notes, oldest first. Its length never passes `capacity`.
    notes: Vec<Note<Id>>,
    capacity: usize,
    losses: Losses,
    /// The RPN sequences of MIDI 1.0 input.
    translator: Translator,
    out: Vec<Event<Id>>,
}

impl<Id: Copy + Eq, L: Layout> Clone for Receiver<Id, L> {
    /// A copy with the original's room: a derived clone would shrink it, and a message would
    /// then allocate.
    fn clone(&self) -> Self {
        let mut notes = Vec::with_capacity(self.notes.capacity());
        notes.extend_from_slice(&self.notes);
        Self {
            group: self.group,
            channels: self.channels,
            monophonic: self.monophonic,
            notes,
            capacity: self.capacity,
            losses: self.losses,
            translator: self.translator.clone(),
            out: Vec::with_capacity(self.out.capacity()),
        }
    }
}

impl<Id: Copy + Eq, L: Layout> Receiver<Id, L> {
    /// The most packets [`chase`](Self::chase) writes: two MPE Configuration Messages and, for
    /// each Channel, its sensitivity, mode, Pitch Bend, Channel Pressure and CC 74, the last
    /// twice for one whose CC 74 is routed.
    pub const CHASE_MESSAGES: usize = 2 + 16 * 6;

    /// The most events one call of a receiver of `capacity` notes reports: three values of
    /// every note, or every note stopped and every channel reset, and a start's four.
    #[must_use]
    pub const fn max_events(capacity: NonZeroUsize) -> usize {
        3 * capacity.get() + 16 + 4
    }

    /// A receiver of `group` with no zone, which keeps at most `capacity` notes. Allocates;
    /// nothing else does.
    #[must_use]
    pub fn new(group: Group, capacity: NonZeroUsize) -> Self {
        let out = Vec::with_capacity(Self::max_events(capacity));
        let capacity = capacity.get();
        Self {
            group,
            channels: Channels {
                layout: None,
                controls: [NEUTRAL; 16],
            },
            monophonic: [false; 16],
            notes: Vec::with_capacity(capacity),
            capacity,
            losses: Losses::ZERO,
            translator: Translator::new(),
            out,
        }
    }

    /// Returns the zones in force, with the Pitch Bend Sensitivities the messages have set.
    #[must_use]
    pub fn layout(&self) -> Option<&L> {
        self.channels.layout.as_ref()
    }

    /// Takes `layout` as the zones: what the application configured, or what the MPE Profile
    /// enabled. The notes of each channel that enters or leaves MPE control, or moves to
    /// another zone, are stopped, and the channel's controls are reset (M1-100 section 2.2.3,
    /// M2-120 section 3.3). A note that stays is told its pitch if a sensitivity changed it.
    pub fn set_layout(&mut self, layout: Option<L>) -> &[Event<Id>] {
        self.out.clear();
        let mut layout = layout;
        if let Some(new) = &mut layout {
            new.take_over(self.channels.layout.as_ref());
        }
        self.apply(layout);
        &self.out
    }

    /// Returns the RPN 0 (Pitch Bend Sensitivity) that a Data Increment or Decrement
    /// (`controller`, RP-018) makes of the sensitivity the zones give `channel`, for a caller
    /// that knows RPN 0 is selected there. `None` for another controller or a channel of no
    /// zone.
    #[must_use]
    pub fn sensitivity_after_step(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
    ) -> Option<ChannelVoice> {
        let step = DataStep::from_controller(controller)?;
        let now = self.channels.layout?.pitch_bend_sensitivity(channel)?;
        let data = step.apply(Rpn::PITCH_BEND_SENSITIVITY, now.to_data_entry());
        Some(ChannelVoice::RegisteredController {
            controller: Rpn::PITCH_BEND_SENSITIVITY,
            value: ControlValue::from(data),
        })
    }

    /// Reads a MIDI 1.0 Channel Voice message of `channel` as MIDI 2.0 by the Default
    /// Translation (M2-104 Appendix D.3), for [`receive`](Self::receive),
    /// [`start`](Self::start) or [`note_off`](Self::note_off): a Note On at velocity 0 is a
    /// Note Off. `None` for a message that is part of a sequence not yet complete.
    ///
    /// RPN 0 (Pitch Bend Sensitivity) and RPN 6 (the MPE Configuration Message) are complete at
    /// their Data Entry MSB, since neither needs the LSB, and a Data Increment or Decrement
    /// (RP-018) of RPN 0 comes back as the sensitivity it makes.
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: channel_voice::Message,
    ) -> Option<ChannelVoice> {
        let address = self.address(channel);
        let mut entry = false;
        if let channel_voice::Message::ControlChange { controller, .. } = message {
            entry = controller == ControllerNumber::DATA_ENTRY_MSB;
            if self.translator.selected_registered(address) == Some(Rpn::PITCH_BEND_SENSITIVITY)
                && let Some(voice) = self.sensitivity_after_step(channel, controller)
            {
                return Some(voice);
            }
        }
        let packet = Ump::from(Message::Midi1ChannelVoice(address, message));
        let mut packet = self.translator.push(packet);
        if entry
            && matches!(
                self.translator.selected_registered(address),
                Some(Rpn::PITCH_BEND_SENSITIVITY | Rpn::MPE_CONFIGURATION_MESSAGE)
            )
        {
            packet = packet.or_else(|| self.translator.flush_channel(address));
        }
        match packet?.decode() {
            Ok(Message::Midi2ChannelVoice(_, voice)) => Some(voice),
            _ => None,
        }
    }

    /// Reads one Channel Voice message of `channel`: the zone configuration, the controls of
    /// notes, the sensitivities and the mode messages. A Note On or Note Off does nothing
    /// here: they are [`start`](Self::start)'s, which takes the note's id, and
    /// [`note_off`](Self::note_off)'s.
    ///
    /// An MPE Configuration Message (M1-100 section 2.2.1) is read on any channel it may
    /// arrive on, whether or not the channel is in a zone, when the [`Layout`] has one.
    pub fn receive(&mut self, channel: MidiChannel, voice: ChannelVoice) -> Received<'_, Id> {
        self.out.clear();
        let scope = self.read(channel, voice);
        Received {
            scope,
            events: &self.out,
        }
    }

    /// Starts a note under the caller's `id` with the values its channels have been sent, and
    /// reports [`NoteEvent::Started`] and each value that is not the neutral one. An
    /// [`Attribute`] pitch is the note's own pitch before any bend (M2-104 section 7.4.15).
    ///
    /// Nothing is kept for a channel in no zone ([`Scope::Conventional`]), or for a note the
    /// zone does not take (`None`). On a monophonic Member Channel the older notes of the
    /// channel are stopped first.
    pub fn start(
        &mut self,
        channel: MidiChannel,
        note: NoteNumber,
        attribute: Attribute,
        id: Id,
    ) -> Received<'_, Id> {
        self.out.clear();
        let scope = self.start_note(channel, note, attribute, id);
        Received {
            scope,
            events: &self.out,
        }
    }

    /// Returns the note a Note Off of `note` on `channel` is for, the oldest that has had
    /// none, and releases it: it keeps its Member Channel's values from here and goes on
    /// following the Manager Channel. `None` when there is no such note.
    pub fn note_off(&mut self, channel: MidiChannel, note: NoteNumber) -> Option<Id> {
        let channels = &self.channels;
        let found = self
            .notes
            .iter_mut()
            .find(|n| n.channel == channel && n.key == note && n.released.is_none())?;
        found.released = Some(channels.member_part(found));
        Some(found.id)
    }

    /// The note `id` is released as at its Note Off, by a rule of the caller's: it keeps its
    /// Member Channel's values from here. Nothing for a note already released, or not kept.
    pub fn release(&mut self, id: Id) {
        let channels = &self.channels;
        if let Some(note) = self
            .notes
            .iter_mut()
            .find(|note| note.id == id && note.released.is_none())
        {
            note.released = Some(channels.member_part(note));
        }
    }

    /// Releases every note of every zone, each an [`Event::Release`]: what a port whose
    /// Active Sensing stopped asks (MIDI 1.0 Detailed Specification, Active Sensing). The
    /// zones and what the channels were told stay.
    pub fn turn_voices_off(&mut self) -> &[Event<Id>] {
        self.out.clear();
        for manager in MidiChannel::all() {
            if self.channels.manager_of(manager) == Some(manager) {
                self.release_all(Scope::Zone(manager));
            }
        }
        &self.out
    }

    /// Returns the receiver to the state [`new`](Self::new) gave, as a System Reset (`FF`)
    /// asks: it returns a device to its power-up condition and turns its voices off (MIDI 1.0
    /// Detailed Specification, System Reset). [`receive`](Self::receive) reads Channel Voice
    /// messages only, so the caller calls this at a System Reset of the receiver's Group.
    ///
    /// No zone is left, those of [`set_layout`](Self::set_layout) included, and with the
    /// zones go their Pitch Bend Sensitivities and modes. Every note is stopped, a released
    /// one too, and each Channel leaving MPE control has its controls reset (M1-100 section
    /// 2.2.3). No parameter stays selected, and no Data Entry or velocity prefix from before
    /// the Reset reaches a later message. The [losses](Self::losses) are kept.
    ///
    /// M1-100 has no clause on System Reset. A device may be in MPE Mode on power-up (section
    /// 2.2.2): an application whose instrument is gives that layout to
    /// [`set_layout`](Self::set_layout) after this.
    pub fn system_reset(&mut self) -> &[Event<Id>] {
        self.out.clear();
        self.apply(None);
        self.monophonic = [false; 16];
        self.translator.reset();
        &self.out
    }

    /// Forgets every note, and keeps the zones and what the channels were told.
    pub fn forget_notes(&mut self) {
        self.notes.clear();
    }

    /// Forgets every note and everything the channels were told, their modes too, and keeps
    /// the zones with their Pitch Bend Sensitivities and the [losses](Self::losses).
    pub fn reset_controls(&mut self) {
        self.notes.clear();
        self.channels.controls = [NEUTRAL; 16];
        let layout = self.channels.layout;
        for manager in MidiChannel::all() {
            self.monophonic[usize::from(manager.get())] =
                layout.is_some_and(|layout| layout.is_monophonic(manager));
        }
        self.translator.reset();
    }

    /// Returns what the Pitch Bends of note `id`'s Member and Manager Channels add to its own
    /// pitch, each over its sensitivity, or `None` for a note this receiver does not keep.
    #[must_use]
    pub fn pitch_bend(&self, id: Id) -> Option<Semitones> {
        let note = self.notes.iter().find(|note| note.id == id)?;
        Some(self.channels.pitch_bend(note))
    }

    /// Takes CC 74 of `channel` away from the third dimension (`routed`), or gives it back:
    /// what a Controller Destination Setting that routes it asks (General MIDI 2 section 4.6.2,
    /// "it will now only control what the most recent Controller Destination Setting message
    /// specifies"). MPE (M1-100 section 2.2.8) has a receiver respond to CC 74 and combine the
    /// two Channels' for each note, and leaves what it controls to the manufacturer, so a routed
    /// one is still received and combined, as the [routed position](Self::routed_position).
    ///
    /// Routing it leaves each note's timbre where it was, and starts the position there. Giving
    /// it back returns the Channel's third dimension to the centre (section 4.6.2, "that
    /// controller will be reset to its default") and tells the notes. A Channel that enters or
    /// leaves a zone has nothing routed. For a Channel in no zone it does nothing.
    pub fn route_timbre(&mut self, channel: MidiChannel, routed: bool) -> &[Event<Id>] {
        self.out.clear();
        let Some(manager) = self.channels.manager_of(channel) else {
            return &self.out;
        };
        let controls = &mut self.channels.controls[usize::from(channel.get())];
        if routed {
            controls.routed = Some(controls.position());
        } else if controls.routed.take().is_some() {
            controls.timbre = ControlValue::CENTER;
            let scope = if channel == manager {
                Scope::Zone(manager)
            } else {
                Scope::Member(channel)
            };
            self.tell_all(scope, Changed::Timbre);
        }
        &self.out
    }

    /// Returns where CC 74 is for note `id`, its Member Channel's and Manager Channel's
    /// combined as the timbre is, and kept as it was at its Note Off for its Member Channel's
    /// part (M1-100 section 2.2.8): the note's position of a
    /// [routed](Self::route_timbre) CC 74, and its timbre while nothing is routed. `None` for a
    /// note this receiver does not keep.
    #[must_use]
    pub fn routed_position(&self, id: Id) -> Option<ControlValue> {
        let note = self.notes.iter().find(|note| note.id == id)?;
        Some(self.channels.position(note))
    }

    /// Writes what brings a fresh receiver to this one's zones and what their channels were
    /// told, as MIDI 2.0 messages for [`receive`](Self::receive), at most
    /// [`CHASE_MESSAGES`](Self::CHASE_MESSAGES):
    /// [`chase_configuration`](Self::chase_configuration),
    /// [`chase_kept_timbre`](Self::chase_kept_timbre), then
    /// [`chase_controls`](Self::chase_controls). The notes are not carried, and nor is what is
    /// [routed](Self::route_timbre), which is no channel message: a caller that routes gives the
    /// successor its routing between the last two.
    pub fn chase(&self, mut emit: impl FnMut(Ump)) {
        self.chase_configuration(&mut emit);
        self.chase_kept_timbre(&mut emit);
        self.chase_controls(&mut emit);
    }

    /// Writes the CC 74 that leaves the timbre of each [routed](Self::route_timbre) channel of
    /// a zone where it is here, when that is not the centre: for the successor before it routes.
    pub fn chase_kept_timbre(&self, mut emit: impl FnMut(Ump)) {
        for channel in MidiChannel::all() {
            let controls = self.channels.controls(channel);
            if self.channels.manager_of(channel).is_some()
                && controls.routed.is_some()
                && controls.timbre != NEUTRAL.timbre
            {
                let controller = ControllerNumber::SOUND_CONTROLLER_5;
                let voice = ChannelVoice::control_change(controller, controls.timbre);
                emit(Message::Midi2ChannelVoice(self.address(channel), voice).into());
            }
        }
    }

    /// Writes the MPE Configuration Message of each zone, when the [`Layout`] has one.
    pub fn chase_configuration(&self, mut emit: impl FnMut(Ump)) {
        let configuration = self
            .channels
            .layout
            .map_or([None, None], |layout| layout.configuration_messages());
        for message in configuration.into_iter().flatten() {
            let (channel, voice) = message.to_channel_voice();
            emit(Message::Midi2ChannelVoice(self.address(channel), voice).into());
        }
    }

    /// Writes what each channel of a zone was told: the Pitch Bend Sensitivity of each Manager
    /// Channel and, on its lowest Member Channel, that of the Member Channels; a mode the zone
    /// was switched to; and each Pitch Bend, Channel Pressure and CC 74 that is not neutral, a
    /// [routed](Self::route_timbre) CC 74 where it is not at the timbre it left.
    pub fn chase_controls(&self, mut emit: impl FnMut(Ump)) {
        let Some(layout) = self.channels.layout else {
            return;
        };
        for channel in MidiChannel::all() {
            let Some(manager) = layout.manager_of(channel) else {
                continue;
            };
            let mut send = |voice: ChannelVoice| {
                emit(Message::Midi2ChannelVoice(self.address(channel), voice).into());
            };
            let lowest = MidiChannel::all()
                .find(|&each| each != manager && layout.manager_of(each) == Some(manager));
            if (channel == manager || lowest == Some(channel))
                && let Some(sensitivity) = layout.pitch_bend_sensitivity(channel)
            {
                send(ChannelVoice::RegisteredController {
                    controller: Rpn::PITCH_BEND_SENSITIVITY,
                    value: ControlValue::from(sensitivity.to_data_entry()),
                });
            }
            let monophonic = self.monophonic[usize::from(manager.get())];
            if lowest == Some(channel) && monophonic != layout.is_monophonic(manager) {
                let (controller, count) = if monophonic {
                    (
                        ControllerNumber::MONO_MODE_ON,
                        const { U7::new(1).unwrap() },
                    )
                } else {
                    (ControllerNumber::POLY_MODE_ON, U7::MIN)
                };
                send(ChannelVoice::control_change(controller, count.into()));
            }
            let controls = self.channels.controls(channel);
            if controls.bend != NEUTRAL.bend {
                send(ChannelVoice::PitchBend(controls.bend));
            }
            if controls.pressure != NEUTRAL.pressure {
                send(ChannelVoice::ChannelPressure(controls.pressure));
            }
            let carried = controls.routed.map_or(NEUTRAL.timbre, |_| controls.timbre);
            if controls.position() != carried {
                let controller = ControllerNumber::SOUND_CONTROLLER_5;
                send(ChannelVoice::control_change(
                    controller,
                    controls.position(),
                ));
            }
        }
    }

    /// The note `id` has ended: its voice was freed. Nothing reaches it from here.
    pub fn end(&mut self, id: Id) {
        self.notes.retain(|note| note.id != id);
    }

    /// Returns the values of note `id`, or `None` for a note this receiver does not keep.
    #[must_use]
    pub fn expression(&self, id: Id) -> Option<NoteExpression> {
        let note = self.notes.iter().find(|note| note.id == id)?;
        Some(self.channels.expression(note))
    }

    /// The ids of the notes `scope` reaches, oldest first: every note of a zone, or the notes
    /// of a Member Channel that have had no Note Off. None for
    /// [`Scope::Conventional`], whose notes the receiver does not keep.
    pub fn notes(&self, scope: Scope) -> impl Iterator<Item = Id> {
        self.notes
            .iter()
            .filter(move |note| self.reaches(scope, note))
            .map(|note| note.id)
    }

    /// What was [evicted](Losses::evicted): a note that was dropped for a new one before its
    /// Note Off.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.losses
    }

    fn address(&self, channel: MidiChannel) -> Address {
        Address {
            group: self.group,
            channel,
        }
    }

    fn reaches(&self, scope: Scope, note: &Note<Id>) -> bool {
        match scope {
            Scope::Conventional => false,
            Scope::Zone(manager) => self.channels.manager_of(note.channel) == Some(manager),
            Scope::Member(channel) => note.channel == channel && note.released.is_none(),
        }
    }

    fn apply(&mut self, layout: Option<L>) {
        let old = self.channels;
        self.channels.layout = layout;
        for channel in MidiChannel::all() {
            let before = old.manager_of(channel);
            let after = self.channels.manager_of(channel);
            if before != after {
                self.stop(|note| note.channel == channel);
                self.channels.controls[usize::from(channel.get())] = NEUTRAL;
                self.out.push(Event::ResetControls(channel));
            }
            // A zone's mode is its configuration's until a mode message switches it.
            if after == Some(channel) {
                let configured = layout.is_some_and(|l| l.is_monophonic(channel));
                let was = old.layout.is_some_and(|l| l.is_monophonic(channel));
                if before != after || configured != was {
                    self.monophonic[usize::from(channel.get())] = configured;
                }
            }
        }
        for at in 0..self.notes.len() {
            let note = self.notes[at];
            if old.expression(&note).pitch != self.channels.expression(&note).pitch {
                self.tell(&note, Changed::Pitch);
            }
        }
    }

    fn read(&mut self, channel: MidiChannel, voice: ChannelVoice) -> Option<Scope> {
        if let ChannelVoice::RegisteredController { controller, value } = voice
            && let Ok(message) =
                mcm::Message::try_from((channel, controller, DataEntry::from(value)))
            && let Some(layout) = L::apply_configuration(self.channels.layout, message)
        {
            self.apply(layout);
            return Some(Scope::Zone(message.kind().manager_channel()));
        }
        let Some((layout, manager)) = self
            .channels
            .layout
            .and_then(|layout| Some((layout, layout.manager_of(channel)?)))
        else {
            return Some(Scope::Conventional);
        };
        let monophonic = self.monophonic[usize::from(manager.get())];
        let voice = layout.filter_received(channel, monophonic, voice)?;
        let scope = if channel == manager {
            Scope::Zone(manager)
        } else {
            Scope::Member(channel)
        };
        let at = usize::from(channel.get());
        match voice {
            ChannelVoice::NoteOn { .. } | ChannelVoice::NoteOff { .. } => return None,
            ChannelVoice::PitchBend(bend) => {
                self.channels.controls[at].bend = bend;
                self.tell_all(scope, Changed::Pitch);
            }
            ChannelVoice::ChannelPressure(value) => {
                self.channels.controls[at].pressure = value;
                self.tell_all(scope, Changed::Pressure);
            }
            ChannelVoice::ControlChange { controller, value }
                if controller == ControllerNumber::SOUND_CONTROLLER_5 =>
            {
                let controls = &mut self.channels.controls[at];
                if controls.routed.is_some() {
                    controls.routed = Some(value);
                } else {
                    controls.timbre = value;
                    self.tell_all(scope, Changed::Timbre);
                }
            }
            // Taken only where a note's own channel is the Manager Channel.
            ChannelVoice::PolyPressure { note, value } => {
                for index in 0..self.notes.len() {
                    let found = &mut self.notes[index];
                    if found.channel == channel && found.key == note && found.released.is_none() {
                        found.key_pressure = value;
                        let found = *found;
                        self.tell(&found, Changed::Pressure);
                    }
                }
            }
            ChannelVoice::RegisteredController { controller, value }
                if controller == Rpn::PITCH_BEND_SENSITIVITY =>
            {
                self.set_sensitivity(channel, DataEntry::from(value));
            }
            ChannelVoice::RelativeRegisteredController { controller, data }
                if controller == Rpn::PITCH_BEND_SENSITIVITY =>
            {
                if let Some(now) = layout.pitch_bend_sensitivity(channel) {
                    let word = ControlValue::from(now.to_data_entry()).saturating_add_signed(data);
                    self.set_sensitivity(channel, DataEntry::from(word));
                }
            }
            ChannelVoice::ControlChange { controller, .. } => {
                self.apply_mode_message(channel, scope, controller);
            }
            _ => {}
        }
        Some(scope)
    }

    /// Takes the data of RPN 0 on `channel`; data whose cents are no cents is refused.
    fn set_sensitivity(&mut self, channel: MidiChannel, data: DataEntry) {
        let Ok(sensitivity) = PitchBendSensitivity::try_from(data) else {
            return;
        };
        let Some(mut layout) = self.channels.layout else {
            return;
        };
        layout.set_pitch_bend_sensitivity(channel, sensitivity);
        self.apply(Some(layout));
    }

    /// The Channel Mode messages (M1-100 Appendix E, M2-120 section 4.7), which the layout has
    /// accepted on `channel`. Any other Control Change changes no note.
    fn apply_mode_message(
        &mut self,
        channel: MidiChannel,
        scope: Scope,
        controller: ControllerNumber,
    ) {
        match controller {
            ControllerNumber::ALL_SOUND_OFF => match scope {
                // Every note that sounds, released ones too.
                Scope::Member(channel) => self.stop(|note| note.channel == channel),
                Scope::Zone(manager) => {
                    let channels = self.channels;
                    self.stop(|note| channels.manager_of(note.channel) == Some(manager));
                }
                Scope::Conventional => {}
            },
            ControllerNumber::RESET_ALL_CONTROLLERS => {
                // RP-015 resets the wheel and the pressure; it does not name Control
                // Change 74, nor the sensitivity.
                for each in MidiChannel::all() {
                    let reset = match scope {
                        Scope::Zone(manager) => self.channels.manager_of(each) == Some(manager),
                        _ => each == channel,
                    };
                    if reset {
                        let controls = &mut self.channels.controls[usize::from(each.get())];
                        controls.bend = BendValue::CENTER;
                        controls.pressure = ControlValue::MIN;
                    }
                }
                for index in 0..self.notes.len() {
                    if self.reaches(scope, &self.notes[index]) {
                        if self.notes[index].released.is_none() {
                            self.notes[index].key_pressure = ControlValue::MIN;
                        }
                        let note = self.notes[index];
                        self.tell(&note, Changed::Pitch);
                        self.tell(&note, Changed::Pressure);
                    }
                }
            }
            // Omni and Mono messages end the notes as All Notes Off does (MIDI 1.0 Detailed
            // Specification, Channel Mode messages).
            ControllerNumber::ALL_NOTES_OFF
            | ControllerNumber::OMNI_MODE_OFF
            | ControllerNumber::OMNI_MODE_ON
            | ControllerNumber::MONO_MODE_ON
            | ControllerNumber::POLY_MODE_ON => {
                self.release_all(scope);
                if let Some(layout) = self.channels.layout
                    && let Some(monophonic) = layout.mode_switch(channel, controller)
                    && let Some(manager) = layout.manager_of(channel)
                {
                    self.monophonic[usize::from(manager.get())] = monophonic;
                }
            }
            _ => {}
        }
    }

    fn release_all(&mut self, scope: Scope) {
        for index in 0..self.notes.len() {
            let note = self.notes[index];
            if note.released.is_none() && self.reaches(scope, &note) {
                self.notes[index].released = Some(self.channels.member_part(&note));
                self.out.push(Event::Release(note.id));
            }
        }
    }

    /// Stops and forgets the notes `stops` chooses, oldest first.
    fn stop(&mut self, stops: impl Fn(&Note<Id>) -> bool) {
        let out = &mut self.out;
        self.notes.retain(|note| {
            let stop = stops(note);
            if stop {
                out.push(Event::Stop(note.id));
            }
            !stop
        });
    }

    fn start_note(
        &mut self,
        channel: MidiChannel,
        key: NoteNumber,
        attribute: Attribute,
        id: Id,
    ) -> Option<Scope> {
        let Some((layout, manager)) = self
            .channels
            .layout
            .and_then(|layout| Some((layout, layout.manager_of(channel)?)))
        else {
            return Some(Scope::Conventional);
        };
        let monophonic = self.monophonic[usize::from(manager.get())];
        let on = ChannelVoice::NoteOn {
            note: key,
            velocity: tutti_ump::midi2::Velocity::new(u16::MAX),
            attribute,
        };
        layout.filter_received(channel, monophonic, on)?;
        let scope = if channel == manager {
            Scope::Zone(manager)
        } else {
            if monophonic {
                self.stop(|note| note.channel == channel);
            }
            Scope::Member(channel)
        };
        if self.notes.len() == self.capacity {
            self.evict();
        }
        let note = Note {
            id,
            channel,
            key,
            base: attribute.pitch().unwrap_or_else(|| Pitch::from(key)),
            key_pressure: ControlValue::MIN,
            released: None,
        };
        self.notes.push(note);
        let address = self.address(channel);
        self.out.push(Event::Note(NoteEvent::Started {
            id,
            address,
            note: key,
        }));
        let now = self.channels.expression(&note);
        if now.pitch != Pitch::from(key) {
            self.tell(&note, Changed::Pitch);
        }
        if now.pressure != ControlValue::MIN {
            self.tell(&note, Changed::Pressure);
        }
        if now.timbre != ControlValue::CENTER {
            self.tell(&note, Changed::Timbre);
        }
        Some(scope)
    }

    /// Makes room: the oldest released note goes, else the oldest note, which is told to stop
    /// and counted.
    fn evict(&mut self) {
        let released = self.notes.iter().position(|note| note.released.is_some());
        let gone = self.notes.remove(released.unwrap_or(0));
        if released.is_none() {
            self.out.push(Event::Stop(gone.id));
            self.losses += Losses::evicted(1);
        }
    }

    /// Reports one value of `note`.
    fn tell(&mut self, note: &Note<Id>, changed: Changed) {
        let now = self.channels.expression(note);
        let control = match changed {
            Changed::Pitch => NoteControl::Pitch(now.pitch),
            Changed::Pressure => NoteControl::Pressure(now.pressure),
            Changed::Timbre => {
                NoteControl::Registered(RegisteredPerNoteController::SoundController5, now.timbre)
            }
        };
        self.out.push(Event::Note(NoteEvent::Control {
            id: note.id,
            note: note.key,
            control,
        }));
    }

    /// Reports one value of every note `scope` reaches.
    fn tell_all(&mut self, scope: Scope, changed: Changed) {
        for index in 0..self.notes.len() {
            let note = self.notes[index];
            if self.reaches(scope, &note) {
                self.tell(&note, changed);
            }
        }
    }
}
