//! Reads what an MPE controller plays: which notes each message reaches, and the pitch, pressure
//! and timbre of every note.
//!
//! [`Receiver`] is for one UMP *Group*, a set of 16 MIDI channels. You give it each message as it
//! arrives. It tells you which notes changed, and you can ask for any note's values at any time.
//! It owns no synthesizer voice, starts no thread and never waits.
//!
//! You name each note with an id of your own, such as the number of the voice that plays it, as in
//! [`per_note::PerNoteState`](tutti_ump::per_note::PerNoteState). Changes are reported with that
//! module's [`NoteEvent`]s and [`NoteControl`]s.
//!
//! # Examples
//!
//! See [`Receiver`].
//!
//! # What a note gets
//!
//! A note's values combine its Member Channel's, which are its own, with the Manager Channel's,
//! which are the whole zone's:
//!
//! - **Pitch** is its key, plus the pitch bend of its Member Channel, plus the pitch bend of the
//!   Manager Channel. Each bend is scaled by that channel's own range (M1-100 Appendix C).
//! - **Pressure** (how hard the finger presses) is the greater of the two channels' values.
//! - **Timbre** (Control Change 74, the third dimension, often a finger sliding along the key) is
//!   the Member Channel's, shifted by how far the Manager Channel's is from the centre. It stops at
//!   either end.
//!
//! The specifications ask for a meaningful combination and leave which one to the manufacturer
//! (M1-100 Appendix D). A note also starts from its Attribute Pitch when the Note On carries one.
//!
//! Before any [`NoteEvent::Control`] gives a note a value, it has the pitch of its key, no pressure
//! and a timbre of [`ControlValue::CENTER`].
//!
//! After its Note Off a note still sounds as it fades. It keeps the Member Channel's values as they
//! were, and goes on following the Manager Channel's (M1-100 sections 2.2.6 to 2.2.8).
//!
//! # Controller 74 used for something else
//!
//! An instrument can route Control Change 74 elsewhere with
//! [`route_timbre`](Receiver::route_timbre). The timbre then stays where it was, and the
//! controller's position is read with [`routed_position`](Receiver::routed_position).
//!
//! # Other messages
//!
//! Pedals, Program Change, tuning and other controllers are not acted on here.
//! [`Received::scope`] says which notes such a message reaches, or that the zone ignores it. The
//! `mpe` receiver of the `tutti-general-midi` crate adds them to this one.
//!
//! # Zones
//!
//! The zones and their rules are a [`Layout`]. [`Zones`](crate::Zones) is MPE 1.1
//! (M1-100), which an MPE Configuration Message also sets. The MIDI-CI MPE Profile (M2-120) is in
//! the `tutti-midi-ci-profiles` crate.
//!
//! # Memory
//!
//! [`Receiver::new`] sets aside room for a fixed number of notes, and nothing allocates after that.
//! No call reports more than [`Receiver::max_events`] events. When the receiver is full, a new note
//! takes the place of the oldest released note. If none is released, it takes the oldest note,
//! which you are told to stop, and which is counted in [`losses`](Receiver::losses).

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

/// Which notes a message reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    /// The channel is in no zone: handle the message as ordinary MIDI. The receiver does not
    /// keep these notes.
    Conventional,
    /// Every note of the zone with this Manager Channel, released or not.
    Zone(MidiChannel),
    /// The notes of this Member Channel that have had no Note Off.
    Member(MidiChannel),
}

/// What you should do with a note or a channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// A note started, or one of its values changed.
    Note(NoteEvent<Id>),
    /// Release the note, as at its Note Off. An All Notes Off asks for this.
    Release(Id),
    /// Stop the note at once, with no fade. The receiver has forgotten it.
    Stop(Id),
    /// Return this channel's controls to their defaults: it entered or left a zone.
    ResetControls(MidiChannel),
}

/// What one message did: which notes it reaches and what to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Received<'a, Id> {
    /// The notes the message reaches, or `None` when the zone ignores it.
    pub scope: Option<Scope>,
    /// What to do to notes and channels, in order.
    pub events: &'a [Event<Id>],
}

/// The current pitch, pressure and timbre of one note.
///
/// Each already combines the note's Member Channel with its Manager Channel; see
/// [what a note gets](self#what-a-note-gets).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteExpression {
    /// The pitch the note sounds at, without any Channel Tuning.
    pub pitch: Pitch,
    /// How hard it is pressed.
    pub pressure: ControlValue,
    /// Its third dimension of control, neutral at [`ControlValue::CENTER`].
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

/// Follows the notes played on the MPE zones of one Group of 16 channels.
///
/// `Id` is your name for a note, and `L` says which zones and rules apply, usually
/// [`Zones`](crate::Zones). The receiver starts with no zone: give it some with
/// [`set_layout`](Self::set_layout), or let an MPE Configuration Message do it.
///
/// See [the module docs](self) for how a note's values are worked out.
///
/// # Examples
///
/// Set up a zone, play a note and bend it:
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_midi1::MidiChannel;
/// use tutti_midi1::channel_voice::NoteNumber;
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
/// // Note On and Note Off go to `start` and `note_off`, with your id for the note.
/// let member = MidiChannel::new(1).unwrap(); // the spec's Channel 2
/// let middle_c = NoteNumber::new(60).unwrap();
/// receiver.start(member, middle_c, Attribute::NoAttributeData, 7);
///
/// // Everything else goes to `receive`.
/// receiver.receive(member, ChannelVoice::PitchBend(BendValue::MAX));
/// let pitch = receiver.expression(7).unwrap().pitch;
/// assert_eq!(pitch.to_semitones().get(), 60.0 + 48.0);
///
/// // Released, the note still fades out. Call `end` when its sound is over.
/// assert_eq!(receiver.note_off(member, middle_c), Some(7));
/// receiver.end(7);
/// assert_eq!(receiver.expression(7), None);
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
    /// The copy has room for as many notes as the original, so it does not allocate later.
    // A derived clone would shrink the vectors, and a message would then allocate.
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
    /// The most packets [`chase`](Self::chase) writes.
    ///
    /// That is two MPE Configuration Messages and, for each of the 16 channels, its sensitivity,
    /// mode, Pitch Bend, Channel Pressure and Control Change 74, the last twice when it is routed.
    pub const CHASE_MESSAGES: usize = 2 + 16 * 6;

    /// Returns the most events one call reports, for a receiver that keeps `capacity` notes.
    ///
    /// Use it to size your own buffer. It covers three values of every note, or every note stopped
    /// and every channel reset, plus the four events of a new note.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_mpe::Zones;
    /// use tutti_mpe::receiver::Receiver;
    ///
    /// // Three per note, 16 channel resets and the four events of a new note.
    /// let capacity = NonZeroUsize::new(16).unwrap();
    /// assert_eq!(Receiver::<u32, Zones>::max_events(capacity), 68);
    /// ```
    #[must_use]
    pub const fn max_events(capacity: NonZeroUsize) -> usize {
        3 * capacity.get() + 16 + 4
    }

    /// Creates a receiver for `group` with no zone, keeping at most `capacity` notes.
    ///
    /// It allocates here, and nothing else allocates.
    ///
    /// See [the type's example](Self#examples).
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

    /// Returns the zones in force, with any pitch bend ranges that messages have set.
    #[must_use]
    pub fn layout(&self) -> Option<&L> {
        self.channels.layout.as_ref()
    }

    /// Replaces the zones with `layout`, set by your application or by the MPE Profile.
    ///
    /// A channel that joins a zone, leaves one or moves to another has its notes stopped and its
    /// controls reset (M1-100 section 2.2.3, M2-120 section 3.3). A note that stays is told its new
    /// pitch if a bend range changed. Returns the events this causes.
    ///
    /// # Examples
    ///
    /// Setting zones over ordinary MIDI resets the channels that join, here Channels 1 to 8:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::receiver::{Event, Receiver};
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
    /// let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// let events = receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// assert_eq!(events.len(), 8);
    /// assert!(events.iter().all(|e| matches!(e, Event::ResetControls(_))));
    /// ```
    pub fn set_layout(&mut self, layout: Option<L>) -> &[Event<Id>] {
        self.out.clear();
        let mut layout = layout;
        if let Some(new) = &mut layout {
            new.take_over(self.channels.layout.as_ref());
        }
        self.apply(layout);
        &self.out
    }

    /// Returns the message that sets the range a Data Increment or Decrement gives `channel`.
    ///
    /// `controller` is one of those two Control Changes (RP-018), which step a setting up or down.
    /// Call this only when you know Pitch Bend Sensitivity (RPN 0) is selected on the channel.
    /// Returns `None` for another controller or a channel in no zone. It changes nothing: pass the
    /// result to [`receive`](Self::receive).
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

    /// Turns a MIDI 1.0 message into the MIDI 2.0 one that this receiver reads.
    ///
    /// Use it for a MIDI 1.0 cable, then pass the result to [`receive`](Self::receive),
    /// [`start`](Self::start) or [`note_off`](Self::note_off). The translation is the Default
    /// Translation (M2-104 Appendix D.3): for example, a Note On at velocity 0 is a Note Off.
    ///
    /// Returns `None` while a message is one part of a sequence that is not yet complete. The
    /// sequences for Pitch Bend Sensitivity (RPN 0) and the MPE Configuration Message (RPN 6) are
    /// complete at their Data Entry MSB, since neither needs the second half. A Data Increment or
    /// Decrement (RP-018) of RPN 0 comes back as the range it makes.
    ///
    /// # Examples
    ///
    /// A MIDI 1.0 pitch wheel at its centre:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::receiver::Receiver;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice};
    /// # let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// # receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// # let member = MidiChannel::new(1).unwrap();
    /// # let middle_c = NoteNumber::new(60).unwrap();
    /// use tutti_midi1::{U14, channel_voice::Message};
    ///
    /// let bend = Message::PitchBend(U14::CENTER);
    /// let voice = receiver.translate(member, bend);
    /// assert_eq!(voice, Some(ChannelVoice::PitchBend(BendValue::CENTER)));
    /// ```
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

    /// Reads one message received on `channel`.
    ///
    /// It takes the zone configuration, note controls, pitch bend ranges and mode messages. A Note
    /// On or Note Off does nothing here: pass them to [`start`](Self::start), which takes your id
    /// for the note, and [`note_off`](Self::note_off).
    ///
    /// An MPE Configuration Message (M1-100 section 2.2.1) is read on any channel it may arrive on,
    /// even one in no zone, when the [`Layout`] has one.
    ///
    /// See [the type's example](Self#examples).
    pub fn receive(&mut self, channel: MidiChannel, voice: ChannelVoice) -> Received<'_, Id> {
        self.out.clear();
        let scope = self.read(channel, voice);
        Received {
            scope,
            events: &self.out,
        }
    }

    /// Starts a note, under your `id`, with the values its channels already have.
    ///
    /// It reports [`NoteEvent::Started`], then each value that is not the neutral one. A pitch
    /// carried in the Note On's [`Attribute`] replaces the key's pitch, before any bend (M2-104
    /// section 7.4.15).
    ///
    /// On a channel in no zone ([`Scope::Conventional`]), or for a note the zone does not take
    /// (`None`), nothing is kept. On a Member Channel that plays one note at a time, the older
    /// notes of the channel are stopped first.
    ///
    /// See [the type's example](Self#examples).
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

    /// Releases the oldest sounding note of key `note` on `channel`, and returns its id.
    ///
    /// The note keeps its Member Channel's values from here on, and still follows the Manager
    /// Channel. Returns `None` when there is no such note.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::receiver::Receiver;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice};
    /// # let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// # receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// # let member = MidiChannel::new(1).unwrap();
    /// # let middle_c = NoteNumber::new(60).unwrap();
    /// receiver.start(member, middle_c, Attribute::NoAttributeData, 1);
    /// assert_eq!(receiver.note_off(member, middle_c), Some(1));
    /// assert_eq!(receiver.note_off(member, middle_c), None); // already released
    /// ```
    pub fn note_off(&mut self, channel: MidiChannel, note: NoteNumber) -> Option<Id> {
        let channels = &self.channels;
        let found = self
            .notes
            .iter_mut()
            .find(|n| n.channel == channel && n.key == note && n.released.is_none())?;
        found.released = Some(channels.member_part(found));
        Some(found.id)
    }

    /// Releases note `id` by a rule of your own, as its Note Off would.
    ///
    /// It does nothing for a note already released, or one the receiver does not keep.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::receiver::{Receiver, Scope};
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::Attribute;
    /// # let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// # receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// # let member = MidiChannel::new(1).unwrap();
    /// # let middle_c = NoteNumber::new(60).unwrap();
    /// receiver.start(member, middle_c, Attribute::NoAttributeData, 7);
    /// receiver.release(7);
    /// // Its Note Off finds nothing left to release.
    /// assert_eq!(receiver.note_off(member, middle_c), None);
    /// ```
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

    /// Releases every note of every zone, and returns an [`Event::Release`] for each.
    ///
    /// Call it when a port's *Active Sensing* (a regular "still here" signal) stops (MIDI 1.0
    /// Detailed Specification, Active Sensing). The zones and the channels' values stay.
    pub fn turn_voices_off(&mut self) -> &[Event<Id>] {
        self.out.clear();
        for manager in MidiChannel::all() {
            if self.channels.manager_of(manager) == Some(manager) {
                self.release_all(Scope::Zone(manager));
            }
        }
        &self.out
    }

    /// Returns the receiver to its new state, as a System Reset (`FF`) message asks.
    ///
    /// A System Reset returns a device to its power-up condition and turns its voices off (MIDI 1.0
    /// Detailed Specification, System Reset). [`receive`](Self::receive) does not read it, so call
    /// this when one arrives on the receiver's Group.
    ///
    /// # What is cleared
    ///
    /// - The zones, those of [`set_layout`](Self::set_layout) too, with their pitch bend ranges and
    ///   modes.
    /// - Every note, released ones too, each with an [`Event::Stop`].
    /// - Every channel that leaves a zone gets an [`Event::ResetControls`] (M1-100 section 2.2.3).
    /// - Half-received parameter sequences and velocity prefixes.
    ///
    /// The [losses](Self::losses) are kept.
    ///
    /// # Zones on power-up
    ///
    /// M1-100 has no clause on System Reset. A device may be in MPE Mode on power-up (section
    /// 2.2.2). If yours is, give its zones to [`set_layout`](Self::set_layout) after this.
    pub fn system_reset(&mut self) -> &[Event<Id>] {
        self.out.clear();
        self.apply(None);
        self.monophonic = [false; 16];
        self.translator.reset();
        &self.out
    }

    /// Forgets every note, keeping the zones and the channels' values. It reports no events.
    pub fn forget_notes(&mut self) {
        self.notes.clear();
    }

    /// Forgets every note and every channel value and mode, and reports no events.
    ///
    /// The zones and their pitch bend ranges stay, and so do the [losses](Self::losses).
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

    /// Returns how far note `id` is bent from its own pitch, or `None` if it is not kept.
    ///
    /// This is the Member Channel's bend plus the Manager Channel's, each scaled by its range.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::receiver::Receiver;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice};
    /// # let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// # receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// # let member = MidiChannel::new(1).unwrap();
    /// # let middle_c = NoteNumber::new(60).unwrap();
    /// receiver.start(member, middle_c, Attribute::NoAttributeData, 1);
    /// receiver.receive(member, ChannelVoice::PitchBend(BendValue::MAX));
    /// assert_eq!(receiver.pitch_bend(1).map(|bend| bend.get()), Some(48.0));
    /// assert_eq!(receiver.pitch_bend(2), None);
    /// ```
    #[must_use]
    pub fn pitch_bend(&self, id: Id) -> Option<Semitones> {
        let note = self.notes.iter().find(|note| note.id == id)?;
        Some(self.channels.pitch_bend(note))
    }

    /// Takes Control Change 74 of `channel` away from the timbre, or (`routed` false) gives it
    /// back.
    ///
    /// Use it when a message assigns the controller to something else, as a Controller Destination
    /// Setting does: "it will now only control what the most recent Controller Destination Setting
    /// message specifies" (General MIDI 2 section 4.6.2). MPE has a receiver respond to Control
    /// Change 74 and combine both channels' values, and leaves what it controls to the manufacturer
    /// (M1-100 section 2.2.8). So a routed controller is still received and combined, as the
    /// [routed position](Self::routed_position).
    ///
    /// Routing leaves each note's timbre where it was, and starts the position there. Giving it
    /// back returns the channel's timbre to the centre ("that controller will be reset to its
    /// default", section 4.6.2) and returns the events for the notes. A channel that joins or
    /// leaves a zone has nothing routed. For a channel in no zone this does nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::receiver::Receiver;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice};
    /// # let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// # receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// # let member = MidiChannel::new(1).unwrap();
    /// # let middle_c = NoteNumber::new(60).unwrap();
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// receiver.start(member, middle_c, Attribute::NoAttributeData, 1);
    /// receiver.route_timbre(member, true);
    /// let slide = ControllerNumber::SOUND_CONTROLLER_5; // Control Change 74
    /// receiver.receive(member, ChannelVoice::control_change(slide, ControlValue::MAX));
    ///
    /// assert_eq!(receiver.expression(1).unwrap().timbre, ControlValue::CENTER);
    /// assert_eq!(receiver.routed_position(1), Some(ControlValue::MAX));
    /// ```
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

    /// Returns where Control Change 74 is for note `id`, or `None` if the note is not kept.
    ///
    /// The Member and Manager Channels are combined as for the timbre, and after a Note Off the
    /// Member Channel's part stays as it was (M1-100 section 2.2.8). While nothing is routed this
    /// equals the timbre. See [`route_timbre`](Self::route_timbre) for an example.
    #[must_use]
    pub fn routed_position(&self, id: Id) -> Option<ControlValue> {
        let note = self.notes.iter().find(|note| note.id == id)?;
        Some(self.channels.position(note))
    }

    /// Writes the messages that bring a new receiver to this one's zones and channel values.
    ///
    /// This is a *chase*: use it when playback jumps, or when another receiver takes over. It calls
    /// `emit` with at most [`CHASE_MESSAGES`](Self::CHASE_MESSAGES) MIDI 2.0 packets, for
    /// [`receive`](Self::receive). It runs [`chase_configuration`](Self::chase_configuration),
    /// [`chase_kept_timbre`](Self::chase_kept_timbre) and [`chase_controls`](Self::chase_controls)
    /// in that order.
    ///
    /// Notes are not carried. Nor is [routing](Self::route_timbre), which is not a MIDI message: if
    /// you route, apply it to the new receiver between the last two steps.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::receiver::Receiver;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice};
    /// # let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// # receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// # let member = MidiChannel::new(1).unwrap();
    /// # let middle_c = NoteNumber::new(60).unwrap();
    /// receiver.receive(member, ChannelVoice::PitchBend(BendValue::MAX));
    /// let mut packets = Vec::new();
    /// receiver.chase(|packet| packets.push(packet));
    /// // The zone, two bend ranges and the one bent channel.
    /// assert_eq!(packets.len(), 4);
    ///
    /// // `chase` is these three in turn.
    /// let mut parts = Vec::new();
    /// receiver.chase_configuration(|packet| parts.push(packet));
    /// receiver.chase_kept_timbre(|packet| parts.push(packet));
    /// receiver.chase_controls(|packet| parts.push(packet));
    /// assert_eq!(parts, packets);
    /// ```
    pub fn chase(&self, mut emit: impl FnMut(Ump)) {
        self.chase_configuration(&mut emit);
        self.chase_kept_timbre(&mut emit);
        self.chase_controls(&mut emit);
    }

    /// Writes the timbre of each [routed](Self::route_timbre) channel that is not at the centre.
    ///
    /// Send these to the new receiver before you route the controller there.
    ///
    /// See the example of [`chase`](Self::chase).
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
    ///
    /// See the example of [`chase`](Self::chase).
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

    /// Writes the values the channels of each zone have.
    ///
    /// These are: the pitch bend range of each Manager Channel and, on its lowest Member Channel,
    /// of the Member Channels; a mode the zone was switched to; and each Pitch Bend, Channel
    /// Pressure and Control Change 74 that is not neutral. For a [routed](Self::route_timbre)
    /// channel, Control Change 74 is written where it differs from the kept timbre.
    ///
    /// See the example of [`chase`](Self::chase).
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

    /// Forgets note `id`, whose sound is over.
    ///
    /// Call it when your voice is free again.
    ///
    /// See [the type's example](Self#examples).
    pub fn end(&mut self, id: Id) {
        self.notes.retain(|note| note.id != id);
    }

    /// Returns the values of note `id`, or `None` if the receiver does not keep it.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn expression(&self, id: Id) -> Option<NoteExpression> {
        let note = self.notes.iter().find(|note| note.id == id)?;
        Some(self.channels.expression(note))
    }

    /// Returns the ids of the notes `scope` reaches, oldest first.
    ///
    /// For a zone that is every note; for a Member Channel, the notes that have had no Note Off.
    /// For [`Scope::Conventional`] it returns none, since the receiver does not keep those notes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::receiver::{Receiver, Scope};
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::Attribute;
    /// # let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// # receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// # let member = MidiChannel::new(1).unwrap();
    /// # let middle_c = NoteNumber::new(60).unwrap();
    /// receiver.start(member, middle_c, Attribute::NoAttributeData, 7);
    /// let zone = Scope::Zone(Kind::Lower.manager_channel());
    /// assert_eq!(receiver.notes(zone).collect::<Vec<_>>(), [7]);
    /// assert_eq!(receiver.notes(Scope::Member(member)).collect::<Vec<_>>(), [7]);
    /// ```
    pub fn notes(&self, scope: Scope) -> impl Iterator<Item = Id> {
        self.notes
            .iter()
            .filter(move |note| self.reaches(scope, note))
            .map(|note| note.id)
    }

    /// Returns the count of notes dropped for a new one before their Note Off
    /// ([evicted](Losses::evicted)).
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
