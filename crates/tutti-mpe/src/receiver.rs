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
//! - After its Note Off a note keeps the Member Channel's values as they were and goes on
//!   following the Manager Channel's (M1-100 sections 2.2.6 to 2.2.8).
//!
//! A value that no [`NoteEvent::Control`] has given a note is the neutral one: the pitch of its
//! key, no pressure and a timbre of [`ControlValue::CENTER`].
//!
//! Everything else in a zone (pedals, Program Change, tuning, other controllers) is the
//! caller's: [`Received::scope`] says which notes it reaches, or that the zone ignores it.
//!
//! # Capacity
//!
//! [`Receiver::new`] sizes it, and nothing allocates after that. A note started when it is full
//! takes the place of the oldest released note, else of the oldest note, which is then told to
//! stop and counted in [`losses`](Receiver::losses).

use alloc::vec::Vec;
use core::num::NonZeroUsize;

use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{DataEntry, DataStep, PitchBendSensitivity, Rpn};
use tutti_ump::midi2::{
    Attribute, BendValue, ChannelVoice, ControlValue, Pitch, RegisteredPerNoteController,
};
use tutti_ump::per_note::{NoteControl, NoteEvent};
use tutti_ump::translation::Translator;
use tutti_ump::{Address, Group, Message, Ump};
use tutti_units::{Bipolar, Losses, RoundFrom, Semitones};

use crate::mcm;

mod mpe11;

/// The zones a [`Receiver`] applies, and the receive rules of the specification they are of.
pub trait Layout: Copy {
    /// Returns the Manager Channel of the zone `channel` is in, as its Manager or a Member, or
    /// `None` when it is in no zone.
    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel>;

    /// Returns the Pitch Bend Sensitivity of `channel`, or `None` when it is in no zone.
    fn pitch_bend_sensitivity(&self, channel: MidiChannel) -> Option<PitchBendSensitivity>;

    /// Takes a Pitch Bend Sensitivity that [`received`](Self::received) accepted on `channel`,
    /// for every Channel the specification has it set.
    fn set_pitch_bend_sensitivity(
        &mut self,
        channel: MidiChannel,
        sensitivity: PitchBendSensitivity,
    );

    /// Whether the Member Channels of the zone of `manager` are configured to play one note
    /// each.
    fn is_monophonic(&self, manager: MidiChannel) -> bool;

    /// Returns what a Control Change `controller` on `channel` switches the zone to (`true` for
    /// one note on each Member Channel), or `None` when it switches nothing.
    fn mode_switch(&self, channel: MidiChannel, controller: ControllerNumber) -> Option<bool>;

    /// Returns `voice`, received on `channel` of a zone, as the zone takes it, or `None` when a
    /// receiver ignores it there. `monophonic` is the zone's current mode. A controller that
    /// stands for another message (M2-120 section 4.8) comes back as that message.
    fn received(
        &self,
        channel: MidiChannel,
        monophonic: bool,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice>;

    /// Takes over from `before`, the zones in force (`None` for none), when the application
    /// sets these: what of a zone is the receiver's to keep or to start anew, the
    /// application's value set aside.
    fn take_over(&mut self, before: Option<&Self>);

    /// Returns the zones an MPE Configuration Message makes of the zones `current` (`None` is no
    /// zone, before or after), or `None` when these rules have no such message.
    fn configured(current: Option<Self>, message: mcm::Message) -> Option<Option<Self>>;
}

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
#[derive(Debug)]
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
}

/// The controls of a channel nothing has been sent on.
const NEUTRAL: Controls = Controls {
    bend: BendValue::CENTER,
    pressure: ControlValue::MIN,
    timbre: ControlValue::CENTER,
};

/// The Member Channel's part of a note's values, its bend already over its sensitivity.
#[derive(Clone, Copy, Debug)]
struct MemberPart {
    bend: Semitones,
    pressure: ControlValue,
    timbre: ControlValue,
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
fn semitones(sensitivity: Option<PitchBendSensitivity>, bend: BendValue) -> Semitones {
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
        semitones(sensitivity, self.controls(channel).bend)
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
            }
        } else {
            let controls = self.controls(note.channel);
            MemberPart {
                bend: self.bend(note.channel),
                pressure: controls.pressure,
                timbre: controls.timbre,
            }
        }
    }

    /// A note's values: its Member Channel's part and its Manager Channel's (see the module
    /// docs).
    fn expression<Id>(&self, note: &Note<Id>) -> NoteExpression {
        let member = self.member_part(note);
        let (bend, manager) = self
            .manager_of(note.channel)
            .map_or((Semitones::new(0.0), NEUTRAL), |manager| {
                (self.bend(manager), self.controls(manager))
            });
        let offset = i64::from(manager.timbre.get()) - i64::from(ControlValue::CENTER.get());
        NoteExpression {
            pitch: note
                .base
                .offset_by(Semitones::new(member.bend.get() + bend.get())),
            pressure: member.pressure.max(manager.pressure),
            // Two words are less than 2^31 either side of the centre.
            timbre: member
                .timbre
                .saturating_add_signed(i32::try_from(offset).unwrap_or(i32::MAX)),
        }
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
/// assert_eq!(pitch.note_number().get(), 60.0 + 48.0);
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

impl<Id: Copy + Eq, L: Layout> Receiver<Id, L> {
    /// A receiver of `group` with no zone, which keeps at most `capacity` notes. Allocates;
    /// nothing else does.
    #[must_use]
    pub fn new(group: Group, capacity: NonZeroUsize) -> Self {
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
            // The most one call reports: three values of every note, or every note stopped
            // and every channel reset, and a start's four.
            out: Vec::with_capacity(3 * capacity + 16 + 4),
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
            if let Some(step) = DataStep::from_controller(controller)
                && self.translator.selected_registered(address) == Some(Rpn::PITCH_BEND_SENSITIVITY)
                && let Some(now) = self
                    .channels
                    .layout
                    .and_then(|layout| layout.pitch_bend_sensitivity(channel))
            {
                let data = step.apply(Rpn::PITCH_BEND_SENSITIVITY, now.to_data_entry());
                return Some(ChannelVoice::RegisteredController {
                    controller: Rpn::PITCH_BEND_SENSITIVITY,
                    value: ControlValue::from(data),
                });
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
        let scope = self.begin(channel, note, attribute, id);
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
            && let Some(layout) = L::configured(self.channels.layout, message)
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
        let voice = layout.received(channel, monophonic, voice)?;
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
                self.channels.controls[at].timbre = value;
                self.tell_all(scope, Changed::Timbre);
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
                self.sensitivity(channel, DataEntry::from(value));
            }
            ChannelVoice::RelativeRegisteredController { controller, data }
                if controller == Rpn::PITCH_BEND_SENSITIVITY =>
            {
                if let Some(now) = layout.pitch_bend_sensitivity(channel) {
                    let word = ControlValue::from(now.to_data_entry()).saturating_add_signed(data);
                    self.sensitivity(channel, DataEntry::from(word));
                }
            }
            ChannelVoice::ControlChange { controller, .. } => {
                self.mode_message(channel, scope, controller);
            }
            _ => {}
        }
        Some(scope)
    }

    /// Takes the data of RPN 0 on `channel`; data whose cents are no cents is refused.
    fn sensitivity(&mut self, channel: MidiChannel, data: DataEntry) {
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
    fn mode_message(&mut self, channel: MidiChannel, scope: Scope, controller: ControllerNumber) {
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

    fn begin(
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
        layout.received(channel, monophonic, on)?;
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
