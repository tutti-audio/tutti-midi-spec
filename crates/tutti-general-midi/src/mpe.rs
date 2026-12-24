//! A General MIDI 2 receiver of one Group with MPE zones (M1-100, or the MPE Profile of
//! M2-120): [`Receiver`] joins [`crate::receiver::Receiver`], which keeps every note, with
//! [`tutti_mpe::receiver::Receiver`], which gives the notes of a zone their pitch, pressure and
//! third dimension.
//!
//! It is here, behind the `mpe` feature, because it needs both, and neither of the other two
//! crates could hold it: MPE knows nothing of General MIDI, so `tutti-mpe` does not depend on
//! this crate, and this receiver is the top of the plain ones, so a zone's notes get every rule
//! the other notes do. An instrument that is not a General MIDI one turns its Rhythm Channels
//! off in the [`InitializedMode`](crate::receiver::InitializedMode).
//!
//! Give it what the General MIDI 2 receiver is given ([`receive`](Receiver::receive), with MIDI
//! 1.0 messages through [`translate`](Receiver::translate), and
//! [`receive_universal`](Receiver::receive_universal)), and the zones an MPE Profile enabled
//! ([`set_layout`](Receiver::set_layout)); an MPE Configuration Message sets them by itself. A
//! channel in no zone behaves as without this module.
//!
//! # A note of a zone
//!
//! - **It sounds, is kept and is released as any note**: the damper, Sostenuto, re-damper, All
//!   Notes Off, All Sound Off, exclusive groups and Active Sensing are the General MIDI 2
//!   receiver's, and its [`Event::GeneralMidi`] says start, release and stop.
//! - **Its pitch, pressure and third dimension are its zone's** (M1-100 sections 2.2.6 to
//!   2.2.8 and Appendix C), each an [`Event::Expression`] when it moves: the Member Channel's
//!   Pitch Bend plus the Manager Channel's, on top of the pitch any note of its key would have
//!   (its tuning, Channel Tuning and Master Tuning, or its Attribute Pitch). Neither M1-100 nor
//!   M2-120 takes a zone out of tuning. Its Member Channel's Pitch Bend, Channel Pressure and
//!   CC 74 are read nowhere else. A Manager Channel's Pitch Bend and Channel Pressure reach the
//!   released notes of its zone too, and a Member Channel's stop at the Note Off.
//! - **In Mono mode** (MPE's Mode 4, M1-100 section 2.2.4.2) a new note stops the older one of
//!   its Member Channel. The mode under it stays Poly, so no other rule of Mono applies.
//!
//! # The Manager Channel
//!
//! Its Channel carries what is common to the zone (M1-100 sections 2.1 and 2.3, M2-120 section
//! 4.1), so a message on it is read on every Channel of the zone: the pedals (CC 64 to 67 and
//! 69), Reset All Controllers, All Notes Off, every other Control Change, the Registered and
//! Assignable Controllers (Channel Tuning and the tuning selections among them) and Program
//! Change. Not so:
//!
//! - what both kinds of Channel have (M1-100 section 2.3.2): Pitch Bend, Channel Pressure and
//!   CC 74, which are combined for each note, RPN 0 and the MPE Configuration Message;
//! - Portamento Control (CC 84), which names the source of one Channel's next note;
//! - the Legato Footswitch (CC 68), which would make the Channels Mono apart from MPE's Mode 4.
//!
//! Read on every Channel of the zone, a Manager Channel's Control Change and Program Change
//! replace what a Member Channel had, and a later one of the Member Channel replaces them
//! there: MPE says they are the zone's (section 2.3) and gives no rule for the two together.
//!
//! What M1-100 section 2.3.1 has a receiver ignore on a Member Channel, the zones refuse there.
//! A Member Channel's Reset All Controllers resets that Channel and leaves the pedals, which are
//! the Manager's. A Mode message acts as All Notes Off on the Channels the zone reads it for.
//!
//! Per-note messages (Poly Pressure and the MIDI 2.0 per-note controllers, bend and
//! management) do not reach a zone's notes, but for the Poly Pressure MPE allows on a Manager
//! Channel: MPE's expression is by Channel.
//!
//! # Controller Destination Setting
//!
//! Neither M1-100 nor M2-120 speaks of it, and it names a Channel: one that names a Manager
//! Channel is read on every Channel of the zone, as that Channel's other messages are, and one
//! that names a Member Channel on that Channel alone.
//!
//! - **A routed Control Change does only what its message says** (General MIDI 2 section 4.6.2),
//!   in a zone as out of it: a routed controller of the Manager Channel does its own job on no
//!   Channel of the zone.
//! - **A routed CC 74 is not the third dimension**: each note's stays where it was, and no
//!   event tells it. M1-100 section 2.2.8 has a receiver respond to CC 74 and combine the two
//!   Channels' for each note, and leaves what it controls to the manufacturer, so the two
//!   Channels' still combine, and stop at the Note Off, as the position of
//!   [`routed_control`](Receiver::routed_control).
//! - **Pitch Control is by note** where Channel Pressure or CC 74 is its source: each note's
//!   own combined value times the range. A routed Channel Pressure stays the note's pressure,
//!   as out of a zone (section 3.7 has it add to the timbre's own response).
//!
//! # General MIDI inside a zone
//!
//! A zone is one instrument with the Manager Channel's program (M1-100 section 2.3.3), and its
//! keys are pitches, so every Channel of a zone is a Melody Channel, Channel 10 too: a Bank
//! Select for percussion changes no role there. Neither M1-100 nor M2-120 speaks of General
//! MIDI, and General MIDI 2 not of MPE. A GM System message resets the notes, controllers and
//! tuning as ever, and leaves the zones and their Pitch Bend Sensitivities, which are MPE's
//! configuration.
//!
//! # Changing zones
//!
//! An MPE Configuration Message, or [`set_layout`](Receiver::set_layout), stops every note of
//! each Channel that enters or leaves MPE control, or moves to another zone, and returns the
//! Channel to what the device's status gives it (M1-100 section 2.2.3, M2-120 section 3.3).
//!
//! A Manager Channel's messages are the whole zone's (M1-100 sections 1.5.1, 2.1 and 2.3.1), so
//! a Member Channel that enters its zone later, as the zone grows or takes Channels from the
//! other, is first cleared as above and then given what the Manager Channel has been told: its
//! pedals, controllers, parameters, program and Controller Destination Settings, and its tuning
//! program, bank and equal temperament. Its Pitch Bend, Channel Pressure and CC 74 reach the
//! new Channel's notes by being combined with that Channel's own, and the Pitch Bend
//! Sensitivities are what the MPE Configuration Message sets (section 2.2.5), or what the zones
//! keep. A Manager Channel that itself enters MPE control has nothing to give: it is cleared
//! too. M1-100 has no clause on a Channel that joins a zone.
//!
//! # Capacity
//!
//! [`Receiver::new`] sizes it from the General MIDI 2 receiver's [`Config`], and nothing
//! allocates after that; no call reports more than [`Receiver::max_events`].
//!
//! ```
//! use core::num::NonZeroUsize;
//! use tutti_general_midi::mpe::{Event, Receiver};
//! use tutti_general_midi::receiver::Config;
//! use tutti_midi1::channel_voice::NoteNumber;
//! use tutti_midi1::{MidiChannel, U7};
//! use tutti_mpe::Zones;
//! use tutti_mpe::zone::{Configuration, Kind, MemberCount};
//! use tutti_ump::Group;
//! use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
//! use tutti_units::Semitones;
//! use tutti_universal_sysex::tuning::Capacity;
//!
//! let config = Config::new(
//!     NonZeroUsize::new(64).unwrap(),
//!     Semitones::new(48.0),
//!     Capacity::DEFAULT,
//! );
//! let mut receiver = Receiver::<u32>::new(Group::MIN, config);
//! let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
//! receiver.set_layout(Some(Zones::from_zone(lower.into())));
//!
//! let member = MidiChannel::new(1).unwrap();
//! let key = NoteNumber::new(60).unwrap();
//! let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
//! receiver.receive(member, on, 1, |_| None);
//! let bend = ChannelVoice::PitchBend(BendValue::MAX);
//! let received = receiver.receive(member, bend, 2, |_| None);
//! assert!(matches!(received.events, [Event::Expression(_)]));
//! assert_eq!(receiver.pitch(1), Some(Semitones::new(108.0)));
//! ```

use alloc::vec::Vec;

use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_mpe::receiver::{self as mpe, NoteExpression};
use tutti_mpe::{Layout, Zones, mcm};
use tutti_ump::midi2::{Bank, ChannelVoice, ControlValue, Pitch};
use tutti_ump::per_note::{NoteControl, NoteEvent};
use tutti_ump::receiver::{self as channel_voice, NoteData};
use tutti_ump::{Address, Group, Message, Ump};
use tutti_units::{Losses, Normalized, RoundFrom, Semitones};
use tutti_universal_sysex::controller_destination_setting;
use tutti_universal_sysex::receiver as universal_receiver;
use tutti_universal_sysex::tuning::{KeyTable, Name, NoSuchTuning};
use tutti_universal_sysex::{Addressed, Recipient, Universal, universal};

use crate::channel::{PERCUSSION_BANK, Role};
use crate::controller_destination_setting::{ControlChange, Ranges};
use crate::receiver::{self as general_midi, Config};
use crate::system_message::Status;

/// The notes a message reaches, as the zones' receiver says it.
pub use tutti_mpe::receiver::Scope;

/// What the caller is to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// What the General MIDI 2 receiver says: start, move, release or stop a note, or what it
    /// says of the channels in no zone. It says no channel pitch and no retune of a zone's
    /// Channels and notes: those are [`Expression`](Self::Expression)'s.
    GeneralMidi(general_midi::Event<Id>),
    /// A value of a note of a zone, a [`NoteEvent::Control`]: its
    /// [pitch](NoteControl::Pitch), the whole of it, with nothing of its channel's to add; its
    /// [pressure](NoteControl::Pressure); or its third dimension, as the registered Per-Note
    /// Controller Sound Controller 5. A value no event has given a note is its key's pitch, no
    /// pressure and a centred third dimension.
    Expression(NoteEvent<Id>),
}

/// What a message did.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Received<'a, Id> {
    /// The strike a Note On started or a Note Off ended, or `None` when the message was for no
    /// note.
    pub note: Option<Id>,
    /// The notes the message reaches, or `None` when the zones have a receiver ignore it. A
    /// caller that reads a message itself, a Program Change or a controller of its own,
    /// applies it to the Channels this says: those of the zone for
    /// [`Scope::Zone`], the one it arrived on for [`Scope::Member`] and
    /// [`Scope::Conventional`].
    pub scope: Option<Scope>,
    /// What to do, in order.
    pub events: &'a [Event<Id>],
}

/// What a Universal message did.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Response<'a, Id> {
    /// What to do, in order.
    pub events: &'a [Event<Id>],
    /// The message to send back, or `None` when the one read asks for none.
    pub reply: Option<Addressed>,
}

/// The number of MIDI Channels.
const CHANNELS: usize = 16;

/// What the two receivers said during one call, copied out of them before it is read.
#[derive(Debug)]
struct InnerEvents<Id> {
    general_midi: Vec<general_midi::Event<Id>>,
    zones: Vec<mpe::Event<Id>>,
}

/// The receiver, over the caller's note id `Id` and the zones' rules `L`. See the module docs.
#[derive(Debug)]
pub struct Receiver<Id, L = Zones> {
    group: Group,
    general_midi: general_midi::Receiver<Id>,
    zones: mpe::Receiver<Id, L>,
    /// The zones the instrument configured, which [`reset`](Self::reset) returns to.
    initialized_layout: Option<L>,
    inner_events: InnerEvents<Id>,
    out: Vec<Event<Id>>,
}

/// The pedals of a whole zone, each on from 64 (M1-100 section 2.3.1).
const PEDALS: [ControllerNumber; 5] = [
    ControllerNumber::DAMPER_PEDAL,
    ControllerNumber::SOSTENUTO,
    ControllerNumber::SOFT_PEDAL,
    ControllerNumber::LEGATO_FOOTSWITCH,
    ControllerNumber::HOLD_2,
];

/// Controllers Controller Destination Setting can route that have no job of their own here.
const SPARE: [ControllerNumber; 4] = [
    ControllerNumber::MODULATION_WHEEL,
    ControllerNumber::GENERAL_PURPOSE_CONTROLLER_1,
    ControllerNumber::GENERAL_PURPOSE_CONTROLLER_2,
    ControllerNumber::GENERAL_PURPOSE_CONTROLLER_3,
];

/// Whether `controller` is one of the [`PEDALS`].
fn is_pedal(controller: ControllerNumber) -> bool {
    PEDALS.contains(&controller)
}

/// Whether `controller` sets the Channel's mode, which the zone reads.
fn is_mode_message(controller: ControllerNumber) -> bool {
    [
        ControllerNumber::OMNI_MODE_OFF,
        ControllerNumber::OMNI_MODE_ON,
        ControllerNumber::MONO_MODE_ON,
        ControllerNumber::POLY_MODE_ON,
    ]
    .contains(&controller)
}

/// Whether `voice` is a message of a zone that only the zone reads: what both its Manager and
/// its Member Channels have (M1-100 section 2.3.2), its configuration, what is by note, and the
/// Legato Footswitch.
fn is_for_zone_only(voice: ChannelVoice) -> bool {
    match voice {
        ChannelVoice::PitchBend(_) | ChannelVoice::ChannelPressure(_) => true,
        ChannelVoice::ControlChange { controller, .. } => [
            ControllerNumber::SOUND_CONTROLLER_5,
            ControllerNumber::LEGATO_FOOTSWITCH,
        ]
        .contains(&controller),
        ChannelVoice::RegisteredController { controller, .. }
        | ChannelVoice::RelativeRegisteredController { controller, .. } => {
            [Rpn::PITCH_BEND_SENSITIVITY, Rpn::MPE_CONFIGURATION_MESSAGE].contains(&controller)
        }
        ChannelVoice::NoteOn { .. }
        | ChannelVoice::NoteOff { .. }
        | ChannelVoice::PolyPressure { .. }
        | ChannelVoice::RegisteredPerNoteController { .. }
        | ChannelVoice::AssignablePerNoteController { .. }
        | ChannelVoice::PerNotePitchBend { .. }
        | ChannelVoice::PerNoteManagement { .. } => true,
        _ => false,
    }
}

/// Whether `event` says a channel's pitch moved.
fn is_channel_pitch<Id>(event: &general_midi::Event<Id>) -> bool {
    matches!(
        event,
        general_midi::Event::Universal(universal_receiver::Event::ChannelVoice(
            channel_voice::Event::ChannelPitch { .. }
        ))
    )
}

/// Whether `event` is a note's Stop.
fn is_stop<Id>(event: general_midi::Event<Id>) -> bool {
    matches!(
        event,
        general_midi::Event::Universal(universal_receiver::Event::ChannelVoice(
            channel_voice::Event::Note(midi1::Event::Stop(_))
        ))
    )
}

/// `voice` as the General MIDI 2 receiver reads it on a Channel of a zone, or `None` when it
/// does not.
fn general_midi_voice_under_zone(voice: ChannelVoice) -> Option<ChannelVoice> {
    if is_for_zone_only(voice) {
        return None;
    }
    Some(match voice {
        // Its All Notes Off alone: the mode under a zone stays Poly.
        ChannelVoice::ControlChange { controller, .. } if is_mode_message(controller) => {
            ChannelVoice::control_change(ControllerNumber::ALL_NOTES_OFF, ControlValue::MIN)
        }
        // A zone's Channels are Melody Channels.
        ChannelVoice::ProgramChange {
            program,
            bank: Some(Bank { msb, .. }),
        } if msb == PERCUSSION_BANK => ChannelVoice::ProgramChange {
            program,
            bank: None,
        },
        other => other,
    })
}

/// The Channel of the sounding note `id`, and its key.
fn sounding<Id: Copy + Eq>(
    general_midi: &general_midi::Receiver<Id>,
    id: Id,
) -> Option<(MidiChannel, NoteNumber)> {
    let notes = general_midi
        .universal_receiver()
        .channel_voice_receiver()
        .channel_notes();
    let mut sounding = notes.sounding_notes();
    sounding
        .find(|note| note.0 == id)
        .map(|(_, channel, key)| (channel, key))
}

/// The pitch of note `id` of a zone: the pitch the General MIDI 2 receiver gives it, with the
/// pitch bends of its two Channels, and with what its Channel's routings add taken from the
/// note's own values in place of the Channel's.
fn zone_pitch<Id: Copy + Eq, L: Layout>(
    general_midi: &general_midi::Receiver<Id>,
    zones: &mpe::Receiver<Id, L>,
    id: Id,
) -> Option<Pitch> {
    let expression = zones.expression(id)?;
    let bend = zones.pitch_bend(id)?;
    let lower = general_midi.universal_receiver().channel_voice_receiver();
    let own = lower.pitch(id).map(|own| {
        let Some((channel, _)) = sounding(general_midi, id) else {
            return own;
        };
        let routed_timbre = general_midi
            .is_routed(channel, ControllerNumber::SOUND_CONTROLLER_5)
            .then(|| zones.routed_position(id))
            .flatten();
        let pressure = Normalized::round_from(expression.pressure);
        own - lower.pitch_control(channel)
            + general_midi.pitch_control_at(channel, pressure.get(), routed_timbre)
    });
    Some(own.map_or(expression.pitch, |own| {
        Pitch::from(const { NoteNumber::new(0).unwrap() }).offset_by(own + bend)
    }))
}

impl<Id: Copy + Eq, L: Layout> Receiver<Id, L> {
    /// The most packets [`chase`](Self::chase) writes.
    pub const CHASE_MESSAGES: usize = 2 * general_midi::Receiver::<u8>::CHASE_MESSAGES
        + mpe::Receiver::<u8, Zones>::CHASE_MESSAGES;

    /// A receiver of `group`'s channels, in no zone, whose General MIDI 2 receiver is built
    /// with `config`. Allocates; nothing else does.
    #[must_use]
    pub fn new(group: Group, config: Config) -> Self {
        let kept = config.kept_notes();
        Self {
            group,
            general_midi: general_midi::Receiver::new(group, config),
            zones: mpe::Receiver::new(group, kept),
            initialized_layout: None,
            inner_events: InnerEvents {
                general_midi: Vec::with_capacity(Self::max_events(&config)),
                zones: Vec::with_capacity(mpe::Receiver::<Id, L>::max_events(kept)),
            },
            out: Vec::with_capacity(Self::max_events(&config)),
        }
    }

    /// This receiver with `layout` as the zones its instrument configures, `None` for no
    /// zone, as it is until this is called. They are in force from here, and
    /// [`reset`](Self::reset) returns to them, as GM System Off returns to the
    /// [`InitializedMode`](crate::receiver::InitializedMode): a device may be in MPE mode at
    /// power-up (M1-100 section 2.2.2). An MPE Configuration Message and
    /// [`set_layout`](Self::set_layout) change the zones in force and not these. For a receiver
    /// that has read nothing: notes of a channel that changes zone are stopped with no event.
    #[must_use]
    pub fn with_initialized_layout(mut self, layout: Option<L>) -> Self {
        self.initialized_layout = layout;
        self.set_layout(layout);
        self
    }

    /// The most events one call of a receiver built with `config` reports: the General MIDI 2
    /// receiver's ([`Config::max_events`]), with what a message of a Manager Channel adds by
    /// being read on each Channel of its zone and, for each note, the values of its zone. A
    /// caller that copies the events out can size its buffer with it.
    #[must_use]
    pub const fn max_events(config: &Config) -> usize {
        config.max_events() + 4 * CHANNELS + 8 * config.kept_notes().get() + 16
    }

    /// Takes `layout` as the zones, as [`mpe::Receiver::set_layout`] does: what the MPE
    /// Profile enabled, what the application configured, or `None` for no zone.
    pub fn set_layout(&mut self, layout: Option<L>) -> &[Event<Id>] {
        self.begin();
        let events = self.zones.set_layout(layout);
        self.inner_events.zones.extend_from_slice(events);
        self.apply_zone_events();
        &self.out
    }

    /// Reads a MIDI 1.0 Channel Voice message of `channel` as MIDI 2.0, for
    /// [`receive`](Self::receive)
    /// ([`general_midi::Receiver::translate`](crate::receiver::Receiver::translate)). A Data
    /// Increment or Decrement of RPN 0 on a Channel of a zone steps the zone's sensitivity.
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        if let midi1_voice::Message::ControlChange { controller, .. } = message
            && self.general_midi.selected_registered(channel) == Some(Rpn::PITCH_BEND_SENSITIVITY)
            && let Some(voice) = self.zones.sensitivity_after_step(channel, controller)
        {
            return Some(voice);
        }
        self.general_midi.translate(channel, message)
    }

    /// Reads one Channel Voice message of `channel`, a Note On as the strike `id`, with
    /// `choose` as in [`general_midi::Receiver::receive`](crate::receiver::Receiver::receive).
    /// See [the module docs](self) for a channel of a zone.
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Received<'_, Id> {
        self.begin();
        let in_a_zone = self.manager_of(channel).is_some();
        let of_a_zone = self.manager_of(channel).map(|manager| {
            if manager == channel {
                Scope::Zone(manager)
            } else {
                Scope::Member(channel)
            }
        });
        let (note, scope) = match message {
            ChannelVoice::NoteOn {
                note, attribute, ..
            } if in_a_zone => {
                let note = self.strike(channel, note, attribute, message, id, choose);
                (note, of_a_zone)
            }
            ChannelVoice::NoteOff { note, .. } if in_a_zone => {
                // The zone keeps the Member Channel's values from here, pedal or no pedal.
                self.zones.note_off(channel, note);
                (
                    self.receive_general_midi(channel, message, id, choose),
                    of_a_zone,
                )
            }
            _ => {
                let received = self.zones.receive(channel, message);
                let scope = received.scope;
                self.inner_events.zones.extend_from_slice(received.events);
                self.apply_zone_events();
                if let (ChannelVoice::ControlChange { controller, .. }, Some(scope)) =
                    (message, scope)
                    && controller == ControllerNumber::SOUND_CONTROLLER_5
                {
                    self.report_routed_timbre(scope);
                }
                let note = match scope {
                    Some(Scope::Conventional) => {
                        self.receive_general_midi(channel, message, id, choose)
                    }
                    Some(scope) => {
                        self.fan_out(scope, channel, message, id);
                        None
                    }
                    None => None,
                };
                (note, scope)
            }
        };
        Received {
            note,
            scope,
            events: &self.out,
        }
    }

    /// Reads one Universal System Exclusive message for this device, as
    /// [`general_midi::Receiver::receive_universal`](crate::receiver::Receiver::receive_universal)
    /// does. A tuning message moves the notes of a zone as any others.
    pub fn receive_universal(&mut self, heard: Addressed) -> Response<'_, Id> {
        self.begin();
        if let Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message)) =
            heard.message
            && let Some(manager) = self.manager_of(message.channel)
        {
            if message.channel == manager {
                for each in MidiChannel::all() {
                    if self.manager_of(each) == Some(manager) {
                        let mut message = message;
                        message.channel = each;
                        self.route_in_zone(heard.device_id, message);
                    }
                }
            } else {
                self.route_in_zone(heard.device_id, message);
            }
            return Response {
                events: &self.out,
                reply: None,
            };
        }
        let response = self.general_midi.receive_universal(heard);
        let reply = response.reply;
        self.inner_events
            .general_midi
            .extend_from_slice(response.events);
        let reset = self
            .inner_events
            .general_midi
            .iter()
            .any(|event| matches!(event, general_midi::Event::Reset(_)));
        self.report_general_midi_events();
        if reset {
            self.zones.reset_controls();
            for channel in MidiChannel::all() {
                if self.manager_of(channel).is_some() {
                    self.make_zone_channel(channel);
                }
            }
        }
        Response {
            events: &self.out,
            reply,
        }
    }

    /// The pitch note `id` sounds at, as a note number: for a note of a zone with its
    /// Channels' pitch bends. `None` for a note this receiver keeps no pitch of.
    #[must_use]
    pub fn pitch(&self, id: Id) -> Option<Semitones> {
        zone_pitch(&self.general_midi, &self.zones, id)
            .map(Pitch::to_semitones)
            .or_else(|| {
                self.general_midi
                    .universal_receiver()
                    .channel_voice_receiver()
                    .pitch(id)
            })
    }

    /// The values of the note `id` of a zone, its pitch as [`pitch`](Self::pitch) says it, or
    /// `None` for a note of no zone.
    #[must_use]
    pub fn expression(&self, id: Id) -> Option<NoteExpression> {
        let mut expression = self.zones.expression(id)?;
        expression.pitch = zone_pitch(&self.general_midi, &self.zones, id)?;
        Some(expression)
    }

    /// The Control Change that Controller Destination Setting routes on the Channel of the
    /// sounding note `id` of a zone, with where it is for that note: for CC 74, the note's
    /// Member Channel's and Manager Channel's combined as its third dimension would be, and for
    /// any other, the Channel's. `None` when the Channel routes none. What it adds to the pitch
    /// is in [`pitch`](Self::pitch) already; the other parameters are the instrument's.
    /// [`controller_destinations`](general_midi::Receiver::controller_destinations) says the
    /// ranges, and on a Channel of a zone not where CC 74 is, which is by note.
    #[must_use]
    pub fn routed_control(&self, id: Id) -> Option<ControlChange> {
        let (channel, _) = sounding(&self.general_midi, id)?;
        let position = self.zones.routed_position(id)?;
        let mut routed = self
            .general_midi
            .controller_destinations(channel)
            .control_change?;
        if routed.controller.get() == ControllerNumber::SOUND_CONTROLLER_5.get() {
            routed.position = position;
        }
        Some(routed)
    }

    /// The General MIDI 2 receiver: the notes, pedals, controllers, tuning and Master settings.
    #[must_use]
    pub fn general_midi(&self) -> &general_midi::Receiver<Id> {
        &self.general_midi
    }

    /// The MPE receiver: the zones and what their Channels were told of a note's values.
    #[must_use]
    pub fn zones(&self) -> &mpe::Receiver<Id, L> {
        &self.zones
    }

    /// The caller ends note `id` by a rule of its own
    /// ([`general_midi::Receiver::release`](crate::receiver::Receiver::release)): in a zone it
    /// keeps its Member Channel's values from here.
    pub fn release(&mut self, id: Id) {
        self.general_midi.release(id);
        self.zones.release(id);
    }

    /// The sound of note `id` is fading by a rule of the caller's own
    /// ([`general_midi::Receiver::fade`](crate::receiver::Receiver::fade)).
    pub fn fade(&mut self, id: Id) {
        self.general_midi.fade(id);
    }

    /// The sound of note `id` has ended
    /// ([`general_midi::Receiver::end`](crate::receiver::Receiver::end)).
    pub fn end(&mut self, id: Id) {
        self.general_midi.end(id);
        self.zones.end(id);
    }

    /// Turns off every voice of every Channel
    /// ([`general_midi::Receiver::turn_voices_off`](crate::receiver::Receiver::turn_voices_off)):
    /// how to answer an [`active_sensing::Monitor`](tutti_midi1::active_sensing::Monitor)
    /// whose input timed out (General MIDI 2 section 5.1).
    pub fn turn_voices_off(&mut self) -> &[Event<Id>] {
        self.begin();
        self.zones.turn_voices_off();
        let events = self.general_midi.turn_voices_off();
        self.inner_events.general_midi.extend_from_slice(events);
        self.report_general_midi_events();
        &self.out
    }

    /// Forgets every note, key and pedal position, and keeps everything else.
    pub fn forget_notes(&mut self) {
        self.general_midi.forget_notes();
        self.zones.forget_notes();
    }

    /// Returns to the power-up condition, as a System Reset (`FF`) asks (MIDI 1.0 Detailed
    /// Specification, System Reset). [`receive`](Self::receive) reads Channel Voice messages
    /// only, so the caller calls this at a System Reset of the receiver's Group.
    ///
    /// A device may be in MPE mode at power-up (M1-100 section 2.2.2), so the zones are those
    /// [`with_initialized_layout`](Self::with_initialized_layout) gave, at their default Pitch
    /// Bend Sensitivities, or none; an instrument that is in MPE mode at power-up gives there
    /// the Lower Zone of Member Channels 2 to 16 that section recommends. General MIDI 2 has
    /// nothing on System Reset, so the rest is what [`new`](Self::new) gave, the initialised
    /// mode to which GM System Off returns (section 4.9.3), keeping what
    /// [`general_midi::Receiver::reset`](crate::receiver::Receiver::reset) keeps.
    ///
    /// The events are a Stop for every sounding note, of a zone or not, then
    /// [`general_midi::Event::Reset`] of [`Status::Initialized`], then what the zones it
    /// returns to do to their Channels.
    pub fn system_reset(&mut self) -> &[Event<Id>] {
        self.begin();
        // Off and on again, so that nothing of the zones in force is taken over.
        let events = self.zones.system_reset();
        self.inner_events.zones.extend_from_slice(events);
        self.stop_zone_notes();
        for channel in MidiChannel::all() {
            for &event in self.general_midi.clear_channel(channel) {
                if is_stop(event) {
                    self.out.push(Event::GeneralMidi(event));
                }
            }
        }
        self.general_midi.reset();
        self.out.push(Event::GeneralMidi(general_midi::Event::Reset(
            Status::Initialized,
        )));
        self.inner_events.zones.clear();
        let events = self.zones.set_layout(self.initialized_layout);
        self.inner_events.zones.extend_from_slice(events);
        self.apply_zone_events();
        &self.out
    }

    /// [`system_reset`](Self::system_reset) with its events discarded: for a caller that
    /// starts its own sound anew. A GM System message leaves the zones.
    pub fn reset(&mut self) {
        self.system_reset();
    }

    /// Stores `table` as tuning program `program` of `bank`
    /// ([`general_midi::Receiver::set_table`](crate::receiver::Receiver::set_table)).
    ///
    /// # Errors
    ///
    /// [`NoSuchTuning`] when there is no room for that bank or program.
    pub fn set_table(
        &mut self,
        bank: U7,
        program: U7,
        table: KeyTable,
    ) -> Result<(), NoSuchTuning> {
        self.general_midi.set_table(bank, program, table)
    }

    /// Names tuning program `program` of `bank`
    /// ([`general_midi::Receiver::set_name`](crate::receiver::Receiver::set_name)).
    ///
    /// # Errors
    ///
    /// [`NoSuchTuning`] when there is no room for that bank or program.
    pub fn set_name(&mut self, bank: U7, program: U7, name: Name) -> Result<(), NoSuchTuning> {
        self.general_midi.set_name(bank, program, name)
    }

    /// Writes what brings a fresh receiver of the same configuration to this one's zones and
    /// channels. At most [`CHASE_MESSAGES`](Self::CHASE_MESSAGES). Feed the successor every
    /// packet, in order, as [`general_midi::Receiver::chase`](crate::receiver::Receiver::chase)
    /// says.
    ///
    /// The zones come first, since entering one resets a Channel: an MPE Configuration Message
    /// for each, and before them one that turns off each
    /// [initialized](Self::with_initialized_layout) zone this receiver no longer has. Zones that no such message configures (the MPE Profile's) are given to the
    /// successor with [`set_layout`](Self::set_layout) before the first packet. Then the
    /// General MIDI 2 receiver's chase, the Manager Channels and the channels in no zone before
    /// the Member Channels, then what each Member Channel has apart from its Manager Channel.
    /// Then the CC 74 that leaves each routed Channel's third dimension where it is, and the
    /// Controller Destination Settings with the pedals and switches they shape, some Member
    /// Channels' before their Manager Channel's, with what they return to a default written
    /// again. Last each zone Channel's sensitivity, mode, Pitch Bend, Channel Pressure and
    /// CC 74.
    ///
    /// A pedal is rebuilt through the routings that shape it. Some histories of several pedals
    /// routed in one zone are not rebuilt: the successor then has one Member Channel's pedal
    /// otherwise.
    pub fn chase(&self, mut emit: impl FnMut(Ump)) {
        self.chase_deactivations(&mut emit);
        self.zones.chase_configuration(&mut emit);
        if self.zones.layout().is_none() {
            self.general_midi.chase(emit);
            return;
        }
        for members in [false, true] {
            self.general_midi.chase_sections(false, |ump| {
                if self.is_chased(ump, members) {
                    emit(ump);
                }
            });
        }
        self.chase_members(&mut emit);
        // After the General MIDI 2 receiver's GM System message, which resets the zones'
        // Channels, and before the routings, which leave the third dimension where it is.
        self.zones.chase_kept_timbre(&mut emit);
        self.chase_routes(&mut emit);
        self.zones.chase_controls(&mut emit);
    }

    /// Each Member Channel of a zone, with its Manager Channel.
    fn members(&self) -> impl Iterator<Item = (MidiChannel, MidiChannel)> {
        MidiChannel::all().filter_map(|channel| {
            let manager = self.manager_of(channel)?;
            (manager != channel).then_some((channel, manager))
        })
    }

    /// Writes what each Member Channel has apart from its Manager Channel, which is what a
    /// successor has on it by then: the values that differ, one at the value a Channel starts
    /// with among them, and the program, which a Member Channel takes in Mode 4 alone (M1-100
    /// section 2.3.3), so a zone in Mode 3 is switched for it and back.
    fn chase_members(&self, emit: &mut impl FnMut(Ump)) {
        let lower = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        for (channel, manager) in self.members() {
            let of_the_manager = lower.channel(manager);
            lower.channel(channel).chase(of_the_manager, |voice| {
                emit(self.packet(channel, voice));
            });
        }
        for manager in MidiChannel::all() {
            let program = self.general_midi.program(manager);
            let mut apart = self
                .members()
                .filter(|&(channel, of)| {
                    of == manager && self.general_midi.program(channel) != program
                })
                .peekable();
            let Some(&(first, _)) = apart.peek() else {
                continue;
            };
            // The first of them in order need not be the lowest Member Channel.
            let lowest = self
                .members()
                .find(|&(_, of)| of == manager)
                .map_or(first, |(channel, _)| channel);
            let poly = !self
                .zones
                .layout()
                .is_some_and(|layout| layout.is_monophonic(manager));
            let mode = |controller, count: U7| {
                self.packet(
                    lowest,
                    ChannelVoice::control_change(controller, count.into()),
                )
            };
            if poly {
                let one = const { U7::new(1).unwrap() };
                emit(mode(ControllerNumber::MONO_MODE_ON, one));
            }
            for (channel, _) in apart {
                let program = self.general_midi.program(channel);
                let voice = ChannelVoice::ProgramChange {
                    program: program.number,
                    bank: Some(program.bank),
                };
                emit(self.packet(channel, voice));
            }
            if poly {
                emit(mode(ControllerNumber::POLY_MODE_ON, U7::MIN));
            }
        }
    }

    /// The controller `channel`'s Controller Destination Setting routes.
    fn routed_controller(&self, channel: MidiChannel) -> Option<ControllerNumber> {
        let routing = self.general_midi.controller_destinations(channel);
        ControllerNumber::new(routing.control_change?.controller.get())
    }

    /// Writes what `channel` has of `controller` to a successor that has it at its default.
    fn chase_controller(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
        emit: &mut impl FnMut(Ump),
    ) {
        let lower = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let state = lower.channel(channel);
        let mut reset = *state;
        reset.reset_controller(controller, self.general_midi.initial_values());
        state.chase(&reset, |voice| emit(self.packet(channel, voice)));
    }

    /// `voice` on `channel` of the receiver's Group.
    fn packet(&self, channel: MidiChannel, voice: ChannelVoice) -> Ump {
        let address = Address {
            group: self.group,
            channel,
        };
        Message::Midi2ChannelVoice(address, voice).into()
    }

    /// Writes each Channel's Controller Destination Settings and controller positions, a zone's
    /// with its pedals.
    fn chase_routes(&self, emit: &mut impl FnMut(Ump)) {
        for channel in MidiChannel::all() {
            match self.manager_of(channel) {
                None => self.chase_route(channel, emit),
                Some(manager) if manager == channel => self.chase_zone_routes(manager, emit),
                Some(_) => {}
            }
        }
    }

    /// Writes the routings of a zone, and its pedals around them.
    ///
    /// A Member Channel is told no pedal (M1-100 section 2.3.1): it takes the Manager
    /// Channel's, and a routed Channel takes a pedal's lift alone (General MIDI 2 section
    /// 4.6.2). So a Member Channel that routes a pedal is given its value through the Manager
    /// Channel just before it is routed, the lifted ones before any routing, and the Manager
    /// Channel's position is written after them all. A Member Channel with a pedal at its
    /// default while the Manager Channel's is not was returned there by another routing, and
    /// is routed once more for it.
    fn chase_zone_routes(&self, manager: MidiChannel, emit: &mut impl FnMut(Ump)) {
        let lower = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let fresh = self.general_midi.fresh_positions();
        let members = || {
            self.members()
                .filter(move |&(_, of)| of == manager)
                .map(|(channel, _)| channel)
        };
        let state = |channel, pedal| lower.channel(channel).controller(pedal);
        let position = |channel, pedal: ControllerNumber| {
            self.general_midi.positions(channel)[usize::from(pedal.get())]
        };
        // Gives `channel` a switch at `value`: a pedal through the Manager Channel, the
        // Portamento switch, which each Channel has of its own, directly.
        let tell = |channel, switch, value: ControlValue| {
            let to = if is_pedal(switch) { manager } else { channel };
            self.packet(to, ChannelVoice::control_change(switch, value))
        };
        // The pedal or switch a Channel routes, with whether it is down.
        let routed_switch = |channel| {
            let pedal = self
                .routed_controller(channel)
                .filter(|&of| is_pedal(of) || of == ControllerNumber::PORTAMENTO_ON_OFF)?;
            Some((pedal, state(channel, pedal).to_u7().is_on()))
        };

        let routed = self.routed_controller(manager);
        // Routed to take another routing's place: nothing in the zone has it, so returning it
        // to its default changes nothing.
        let spare = SPARE
            .into_iter()
            .find(|&spare| {
                members().chain([manager]).all(|channel| {
                    self.routed_controller(channel) != Some(spare)
                        && [Some(spare), spare.lsb()].into_iter().flatten().all(|of| {
                            let default = fresh[usize::from(of.get())];
                            position(channel, of) == default && state(channel, of) == default
                        })
                })
            })
            .unwrap_or(ControllerNumber::MODULATION_WHEEL);
        let away = |channel, controller, emit: &mut dyn FnMut(Ump)| {
            self.general_midi
                .chase_routing_away(channel, controller, &mut |ump| emit(ump));
        };
        // A pedal Member Channels kept while another routing took the Manager Channel's: all
        // are routed for it, those are routed away and given it, and the Manager Channel's
        // routing away returns the rest to the default.
        for pedal in PEDALS {
            let default = fresh[usize::from(pedal.get())];
            let kept = |channel| position(channel, pedal) != default;
            if kept(manager) {
                continue;
            }
            let Some(first) = members().find(|&channel| kept(channel)) else {
                continue;
            };
            away(manager, pedal, emit);
            for channel in members().filter(|&channel| kept(channel)) {
                away(channel, spare, emit);
            }
            emit(tell(manager, pedal, position(first, pedal)));
            away(manager, spare, emit);
        }
        // What the step above leaves in place, which no value given to the zone may follow.
        let is_kept = |pedal: ControllerNumber| {
            is_pedal(pedal) && position(manager, pedal) == fresh[usize::from(pedal.get())]
        };
        // A lift reaches a Channel that routes the pedal, so lifted values come first, the
        // default before any other. Those of the pedal the Manager Channel routes come before
        // its routing, and the others after it, which would take theirs off.
        for of_the_managers in [true, false] {
            for others in [false, true] {
                for channel in members() {
                    if let Some((pedal, false)) = routed_switch(channel)
                        && is_pedal(pedal)
                        && !is_kept(pedal)
                        && (routed == Some(pedal)) == of_the_managers
                        && (state(channel, pedal) != fresh[usize::from(pedal.get())]) == others
                    {
                        emit(tell(channel, pedal, state(channel, pedal)));
                        self.chase_member_route(channel, manager, emit);
                    }
                }
            }
            if of_the_managers {
                if let Some(pedal) = routed.filter(|&of| is_pedal(of))
                    && state(manager, pedal) != fresh[usize::from(pedal.get())]
                {
                    emit(tell(manager, pedal, state(manager, pedal)));
                }
                self.chase_route(manager, &mut |ump| {
                    // A position at its default would lift what Member Channels kept.
                    let lifts_the_kept = matches!(ump.decode(),
                        Ok(Message::Midi2ChannelVoice(_, ChannelVoice::ControlChange {
                            controller,
                            value,
                        })) if is_kept(controller)
                            && value == fresh[usize::from(controller.get())]);
                    if !lifts_the_kept {
                        emit(ump);
                    }
                });
            }
        }
        // One down at a time, each routed before the next value.
        for channel in members() {
            if let Some((pedal, down)) = routed_switch(channel)
                && (down || !is_pedal(pedal))
                && !is_kept(pedal)
            {
                // The Manager Channel's routing has reached it: another first, to take it off.
                if routed == Some(pedal) {
                    away(channel, spare, emit);
                }
                emit(tell(channel, pedal, state(channel, pedal)));
                self.chase_member_route(channel, manager, emit);
            }
        }
        // The others, and those the Manager Channel's routing has since reached.
        for channel in members() {
            if routed_switch(channel).is_none_or(|(pedal, down)| {
                is_kept(pedal) || !down && is_pedal(pedal) && routed == Some(pedal)
            }) {
                self.chase_member_route(channel, manager, emit);
            }
        }
        let is_routed = |pedal| {
            members()
                .chain([manager])
                .any(|channel| self.routed_controller(channel) == Some(pedal))
        };
        for pedal in PEDALS.into_iter().filter(|&pedal| {
            is_routed(pedal) && position(manager, pedal) != fresh[usize::from(pedal.get())]
        }) {
            emit(tell(manager, pedal, position(manager, pedal)));
        }
        // Those given a value first, as it reaches every Channel that does not route the
        // pedal: among them, those with no pedal to return that another may be given last.
        for (told, waits) in [(true, false), (true, true), (false, false), (false, true)] {
            for channel in members() {
                let Some(own) = self.routed_controller(channel) else {
                    continue;
                };
                // At its default, where the Manager Channel's position or lift is not.
                let at_default = |pedal: ControllerNumber| {
                    let default = fresh[usize::from(pedal.get())];
                    let lift = state(manager, pedal);
                    state(channel, pedal) == default
                        && (position(manager, pedal) != default
                            && position(channel, pedal) == default
                            || lift != default && !lift.to_u7().is_on())
                };
                let mut returned = PEDALS.into_iter().filter(|&of| at_default(of)).peekable();
                if returned.peek().is_none() {
                    continue;
                }
                let down = routed_switch(channel).filter(|&(pedal, _)| {
                    !is_kept(pedal) && state(channel, pedal) != fresh[usize::from(pedal.get())]
                });
                let moved = is_pedal(own)
                    && !is_kept(own)
                    && position(channel, own) != fresh[usize::from(own.get())];
                let others = PEDALS
                    .into_iter()
                    .any(|of| of != own && at_default(of) && is_routed(of));
                if told != (down.is_some() || moved) || waits != others {
                    continue;
                }
                // A routing returns the one before it to its default, so each is routed, then
                // the Channel's own again.
                for pedal in returned {
                    let other = if own == pedal { spare } else { pedal };
                    away(channel, other, emit);
                }
                if let Some((pedal, _)) = down {
                    emit(tell(channel, pedal, state(channel, pedal)));
                }
                if !is_pedal(own) {
                    self.chase_controller(channel, own, emit);
                }
                self.chase_member_route(channel, manager, emit);
                if moved {
                    emit(tell(manager, own, position(channel, own)));
                }
            }
        }
    }

    /// Writes a Member Channel's routing, and again what the routings a successor had on it
    /// before returned to a default: its Manager Channel's, and those that took a pedal off.
    fn chase_member_route(
        &self,
        channel: MidiChannel,
        manager: MidiChannel,
        emit: &mut impl FnMut(Ump),
    ) {
        let routed = self.routed_controller(channel);
        let before = [self.routed_controller(manager)];
        // One it routes itself is written while it still does its own job.
        for controller in before.into_iter().flatten() {
            if routed == Some(controller) && !is_pedal(controller) {
                self.chase_controller(channel, controller, emit);
            }
        }
        // Again, as a routing replaced above may have returned it to the centre.
        self.zones.chase_kept_timbre(|ump| {
            if matches!(ump.decode(), Ok(Message::Midi2ChannelVoice(to, _))
                if to.channel == channel)
            {
                emit(ump);
            }
        });
        self.chase_route(channel, emit);
        for controller in before.into_iter().flatten() {
            if routed != Some(controller) && !is_pedal(controller) {
                self.chase_controller(channel, controller, emit);
            }
        }
    }

    /// Writes one Channel's Controller Destination Settings and controller positions.
    fn chase_route(&self, channel: MidiChannel, emit: &mut impl FnMut(Ump)) {
        let manager = self.manager_of(channel);
        let none = |of| {
            self.general_midi
                .controller_destinations(of)
                .channel_pressure
                == Ranges::default()
        };
        let clear = manager.is_some_and(|manager| !none(manager) && none(channel));
        self.general_midi.chase_route(channel, clear, &mut |ump| {
            // What the zone reads of a Channel is the zone's chase's to write.
            let zone_only = manager.is_some()
                && matches!(ump.decode(), Ok(Message::Midi2ChannelVoice(_, voice))
                    if is_for_zone_only(voice));
            if !zone_only {
                emit(ump);
            }
        });
    }

    /// Writes the MPE Configuration Message that turns off each zone a fresh receiver starts
    /// with and this one does not have.
    fn chase_deactivations(&self, emit: &mut impl FnMut(Ump)) {
        let kinds = |layout: Option<&L>| {
            layout
                .map_or([None, None], Layout::configuration_messages)
                .map(|message| message.map(mcm::Message::kind))
        };
        let now = kinds(self.zones.layout());
        for kind in kinds(self.initialized_layout.as_ref())
            .into_iter()
            .flatten()
        {
            if now.contains(&Some(kind)) {
                continue;
            }
            let (channel, voice) = mcm::Message::Deactivate(kind).to_channel_voice();
            let address = Address {
                group: self.group,
                channel,
            };
            emit(Message::Midi2ChannelVoice(address, voice).into());
        }
    }

    /// What it could not keep, cumulative: both receivers'.
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut losses = self.general_midi.losses();
        losses += self.zones.losses();
        losses
    }

    /// Whether the pass of the Member Channels (`members`), or the one before it, writes `ump`
    /// of the General MIDI 2 receiver's chase.
    fn is_chased(&self, ump: Ump, members: bool) -> bool {
        let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() else {
            return !members;
        };
        let Some(manager) = self.manager_of(address.channel) else {
            return !members;
        };
        // A mode under a zone is the zone's, which its own chase writes.
        let of_the_zone = is_for_zone_only(voice)
            || matches!(voice, ChannelVoice::ControlChange { controller, .. }
                if is_mode_message(controller));
        // A Member Channel's values are compared with its Manager Channel's, not with what a
        // Channel starts with ([`chase_members`](Self::chase_members)).
        let of_the_member = members
            && (matches!(voice, ChannelVoice::ControlChange { controller, .. }
                    if controller != ControllerNumber::PORTAMENTO_CONTROL)
                || matches!(
                    voice,
                    ChannelVoice::ProgramChange { .. }
                        | ChannelVoice::RegisteredController { .. }
                        | ChannelVoice::AssignableController { .. }
                ));
        !of_the_zone && !of_the_member && members == (manager != address.channel)
    }

    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel> {
        self.zones.layout()?.manager_of(channel)
    }

    fn begin(&mut self) {
        self.out.clear();
        self.inner_events.general_midi.clear();
        self.inner_events.zones.clear();
    }

    /// A Note On of a Channel of a zone: the zone says whether it takes the note, and stops
    /// what it takes the place of, before the note starts.
    fn strike(
        &mut self,
        channel: MidiChannel,
        key: NoteNumber,
        attribute: tutti_ump::midi2::Attribute,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        // A strike the id had before, whose sound the caller no longer has.
        self.zones.end(id);
        let received = self.zones.start(channel, key, attribute, id);
        received.scope?;
        self.inner_events.zones.extend_from_slice(received.events);
        self.stop_zone_notes();
        let note = self.receive_general_midi(channel, message, id, choose);
        self.report_zone_events();
        let moved = self.out.iter().any(|event| {
            matches!(event, Event::Expression(NoteEvent::Control {
                id: told,
                control: NoteControl::Pitch(_),
                ..
            }) if *told == id)
        });
        let tuned = zone_pitch(&self.general_midi, &self.zones, id) != Some(Pitch::from(key));
        if !moved && tuned {
            self.report_pitch(id, key);
        }
        note
    }

    /// Gives the General MIDI 2 receiver `message` on `channel` and reports what it says.
    fn receive_general_midi(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        let received = self.general_midi.receive(channel, message, id, choose);
        let note = received.note;
        self.inner_events.general_midi.clear();
        self.inner_events
            .general_midi
            .extend_from_slice(received.events);
        self.report_general_midi_events();
        note
    }

    /// Reads a message the zone takes with `scope` on the Channels of the General MIDI 2
    /// receiver it is for.
    fn fan_out(&mut self, scope: Scope, channel: MidiChannel, message: ChannelVoice, id: Id) {
        let Some(voice) = general_midi_voice_under_zone(message) else {
            return;
        };
        let controller = match voice {
            ChannelVoice::ControlChange { controller, .. } => Some(controller),
            _ => None,
        };
        let reset = controller == Some(ControllerNumber::RESET_ALL_CONTROLLERS);
        match scope {
            // Portamento Control names the source of one Channel's next note.
            Scope::Zone(manager) if controller != Some(ControllerNumber::PORTAMENTO_CONTROL) => {
                for each in MidiChannel::all() {
                    if self.manager_of(each) == Some(manager) {
                        self.receive_general_midi(each, voice, id, |_| None);
                    }
                }
            }
            // The pedals of a Member Channel are its Manager's.
            Scope::Member(member) if reset => {
                self.inner_events.general_midi.clear();
                let events = self.general_midi.reset_controllers(member);
                self.inner_events.general_midi.extend_from_slice(events);
                self.report_general_midi_events();
            }
            _ => {
                self.receive_general_midi(channel, voice, id, |_| None);
            }
        }
    }

    /// Does what the zones said of a change that no note was struck by.
    fn apply_zone_events(&mut self) {
        self.stop_zone_notes();
        let mut index = 0;
        while index < self.inner_events.zones.len() {
            if let mpe::Event::ResetControls(channel) = self.inner_events.zones[index] {
                self.inner_events.general_midi.clear();
                let events = self.general_midi.clear_channel(channel);
                self.inner_events.general_midi.extend_from_slice(events);
                self.report_general_midi_events();
                if self.manager_of(channel).is_some() {
                    self.make_zone_channel(channel);
                }
            }
            index += 1;
        }
        // Once every Channel is cleared: a Manager Channel may follow its Members above.
        let mut index = 0;
        while index < self.inner_events.zones.len() {
            if let mpe::Event::ResetControls(channel) = self.inner_events.zones[index]
                && let Some(manager) = self.manager_of(channel)
                && manager != channel
            {
                self.follow_manager(manager, channel);
            }
            index += 1;
        }
        self.report_zone_events();
    }

    /// Gives a Member Channel that entered the zone of `manager` what that Channel has been told
    /// for the whole zone. Its Pitch Bend, Channel Pressure, CC 74 and Pitch Bend Sensitivity
    /// are the zone's to combine and set.
    fn follow_manager(&mut self, manager: MidiChannel, channel: MidiChannel) {
        self.inner_events.general_midi.clear();
        let events = self.general_midi.copy_channel(manager, channel);
        self.inner_events.general_midi.extend_from_slice(events);
        self.report_general_midi_events();
        let routed = self
            .general_midi
            .is_routed(channel, ControllerNumber::SOUND_CONTROLLER_5);
        // The Channel has no note yet, so there is nothing to tell.
        self.zones.route_timbre(channel, routed);
    }

    /// A Channel of a zone is a Melody Channel, polyphonic under the zone's own mode.
    fn make_zone_channel(&mut self, channel: MidiChannel) {
        self.inner_events.general_midi.clear();
        let events = self.general_midi.set_role(channel, Role::Melody);
        self.inner_events.general_midi.extend_from_slice(events);
        self.report_general_midi_events();
        self.general_midi.set_mono(channel, false);
    }

    /// The notes the zones stopped go in the General MIDI 2 receiver too.
    fn stop_zone_notes(&mut self) {
        for &event in &self.inner_events.zones {
            if let mpe::Event::Stop(id) = event {
                // Both, so that nothing of it is left: its key counts as up.
                self.general_midi.release(id);
                self.general_midi.end(id);
                let stop = channel_voice::Event::Note(midi1::Event::Stop(id));
                let stop = universal_receiver::Event::ChannelVoice(stop);
                self.out
                    .push(Event::GeneralMidi(general_midi::Event::Universal(stop)));
            }
        }
    }

    /// Reports the values the zones gave their notes.
    fn report_zone_events(&mut self) {
        for index in 0..self.inner_events.zones.len() {
            let mpe::Event::Note(NoteEvent::Control { id, note, control }) =
                self.inner_events.zones[index]
            else {
                continue;
            };
            match control {
                NoteControl::Pitch(_) => self.report_pitch(id, note),
                _ => {
                    self.out
                        .push(Event::Expression(NoteEvent::Control { id, note, control }));
                    if matches!(control, NoteControl::Pressure(_))
                        && self.pressure_bends(id)
                        && !self.zones_told_pitch(id)
                    {
                        self.report_pitch(id, note);
                    }
                }
            }
        }
    }

    /// Whether the Channel Pressure of the Channel of note `id` is routed to Pitch Control.
    fn pressure_bends(&self, id: Id) -> bool {
        sounding(&self.general_midi, id).is_some_and(|(channel, _)| {
            let routing = self.general_midi.controller_destinations(channel);
            routing.channel_pressure.pitch_offset() != Semitones::new(0.0)
        })
    }

    /// Whether what the zones said has note `id`'s pitch among it.
    fn zones_told_pitch(&self, id: Id) -> bool {
        self.inner_events.zones.iter().any(|event| {
            matches!(event, mpe::Event::Note(NoteEvent::Control {
                id: told,
                control: NoteControl::Pitch(_),
                ..
            }) if *told == id)
        })
    }

    /// The pitch of each note `scope` reaches whose Channel routes CC 74 to Pitch Control,
    /// after a CC 74.
    fn report_routed_timbre(&mut self, scope: Scope) {
        let mut index = 0;
        loop {
            let next = self.zones.notes(scope).nth(index);
            let Some(id) = next else {
                break;
            };
            index += 1;
            let Some((channel, key)) = sounding(&self.general_midi, id) else {
                continue;
            };
            let bends = self
                .general_midi
                .is_routed(channel, ControllerNumber::SOUND_CONTROLLER_5)
                && self
                    .general_midi
                    .controller_destinations(channel)
                    .control_change
                    .is_some_and(|routed| routed.ranges.pitch_offset() != Semitones::new(0.0));
            if bends {
                self.report_pitch(id, key);
            }
        }
    }

    /// Whether `channel`'s routings add anything to a pitch.
    fn has_pitch_control(&self, channel: MidiChannel) -> bool {
        let routing = self.general_midi.controller_destinations(channel);
        let none = Semitones::new(0.0);
        routing.channel_pressure.pitch_offset() != none
            || routing
                .control_change
                .is_some_and(|routed| routed.ranges.pitch_offset() != none)
    }

    /// Gives a Channel of a zone a Controller Destination Setting, `message` naming it.
    fn route_in_zone(
        &mut self,
        device_id: Recipient,
        message: controller_destination_setting::Message,
    ) {
        let channel = message.channel;
        let bent = self.has_pitch_control(channel);
        let message = universal::RealTime::ControllerDestinationSetting(message);
        let response = self.general_midi.receive_universal(Addressed {
            device_id,
            message: Universal::RealTime(message),
        });
        self.inner_events.general_midi.clear();
        // The notes' pitches are told below, from their own values.
        self.inner_events.general_midi.extend(
            response
                .events
                .iter()
                .filter(|event| !is_channel_pitch(event)),
        );
        self.report_general_midi_events();
        let routed = self
            .general_midi
            .is_routed(channel, ControllerNumber::SOUND_CONTROLLER_5);
        self.inner_events.zones.clear();
        let events = self.zones.route_timbre(channel, routed);
        self.inner_events.zones.extend_from_slice(events);
        self.report_zone_events();
        if bent || self.has_pitch_control(channel) {
            self.report_channel(channel);
        }
    }

    fn report_pitch(&mut self, id: Id, note: NoteNumber) {
        if let Some(pitch) = zone_pitch(&self.general_midi, &self.zones, id) {
            let control = NoteControl::Pitch(pitch);
            self.out
                .push(Event::Expression(NoteEvent::Control { id, note, control }));
        }
    }

    /// Reports what the General MIDI 2 receiver said, with what it says of the pitch of a
    /// zone's Channels and notes as each note's own, and takes note of the sounds it ended.
    fn report_general_midi_events(&mut self) {
        for index in 0..self.inner_events.general_midi.len() {
            let event = self.inner_events.general_midi[index];
            let general_midi::Event::Universal(universal) = event else {
                self.out.push(Event::GeneralMidi(event));
                continue;
            };
            match universal {
                universal_receiver::Event::ChannelVoice(channel_voice::Event::ChannelPitch {
                    channel,
                    ..
                }) if self.manager_of(channel).is_some() => self.report_channel(channel),
                universal_receiver::Event::Retune { id, .. } if self.is_zone_note(id) => {
                    self.report_sounding(id);
                }
                // A zone's notes take their values from the zone.
                universal_receiver::Event::ChannelVoice(channel_voice::Event::PerNote(
                    NoteEvent::Control { id, .. } | NoteEvent::Reset { id },
                )) if self.is_zone_note(id) => {}
                universal_receiver::Event::ChannelVoice(channel_voice::Event::Note(note)) => {
                    self.out.push(Event::GeneralMidi(event));
                    match note {
                        midi1::Event::Stop(id) => self.zones.end(id),
                        midi1::Event::Retarget { from, .. }
                        | midi1::Event::Retrigger { from, .. } => self.zones.end(from),
                        _ => {}
                    }
                }
                _ => self.out.push(Event::GeneralMidi(event)),
            }
        }
        self.inner_events.general_midi.clear();
    }

    fn is_zone_note(&self, id: Id) -> bool {
        self.zones.expression(id).is_some()
    }

    /// The pitch of each sounding note of `channel` that the zones keep.
    fn report_channel(&mut self, channel: MidiChannel) {
        let notes = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver()
            .channel_notes();
        for (id, on, key) in notes.sounding_notes() {
            if on == channel
                && let Some(pitch) = zone_pitch(&self.general_midi, &self.zones, id)
            {
                let control = NoteControl::Pitch(pitch);
                self.out.push(Event::Expression(NoteEvent::Control {
                    id,
                    note: key,
                    control,
                }));
            }
        }
    }

    /// The pitch of the sounding note `id`.
    fn report_sounding(&mut self, id: Id) {
        let notes = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver()
            .channel_notes();
        let key = notes.sounding_notes().find(|note| note.0 == id);
        if let Some((_, _, key)) = key {
            self.report_pitch(id, key);
        }
    }
}

impl<Id: Copy + Eq, L: Layout> Clone for Receiver<Id, L> {
    /// A copy with the original's room: a derived clone would shrink it, and a message would
    /// then allocate.
    fn clone(&self) -> Self {
        Self {
            group: self.group,
            general_midi: self.general_midi.clone(),
            zones: self.zones.clone(),
            initialized_layout: self.initialized_layout,
            inner_events: InnerEvents {
                general_midi: Vec::with_capacity(self.inner_events.general_midi.capacity()),
                zones: Vec::with_capacity(self.inner_events.zones.capacity()),
            },
            out: Vec::with_capacity(self.out.capacity()),
        }
    }
}
