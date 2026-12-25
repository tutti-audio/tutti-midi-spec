//! A receiver of the notes of one Group's channels in the MIDI 2.0 Protocol: which notes
//! sound, how each moves, what its channel has been told and at what pitch it sounds
//! (M2-104 section 7.4, over the MIDI 1.0 Detailed Specification's rules for notes).
//!
//! [`Receiver`] is one value made of three, so that a message is read once and each fact
//! is kept in one of them:
//!
//! - [`midi1::receiver::Receiver`](crate::midi1::receiver::Receiver)
//!   ([`channel_notes`](Receiver::channel_notes)): the keys that are down, the pedals, the
//!   all-off messages, Mono and Poly, Omni, the Legato Footswitch, Portamento On/Off and
//!   Portamento Control. Its velocity type is [`NoteData`], so a note carries its 16-bit
//!   velocity and attribute, and so does its release.
//! - A [`ControllerState`] for each channel ([`channel`](Receiver::channel)): the value of
//!   every Control Change, Channel Pressure, Pitch Bend and the Registered Controllers.
//! - A [`PerNoteState`] keyed by the same ids: the per-note controllers, Per-Note Pitch Bend,
//!   Poly Pressure and Per-Note Management.
//!
//! It reads MIDI 2.0 Channel Voice messages ([`receive`](Receiver::receive)); MIDI 1.0 ones
//! come in through [`translate`](Receiver::translate), which feeds a [`Translator`]. A Group's
//! channels are separate from every other Group's (section 2.1.2), so a receiver is one
//! Group's, and the caller gives it that Group's messages. It owns no voice, starts no thread,
//! takes no time and never waits. A note is known by the caller's id, which is unique among
//! the notes the receiver keeps.
//!
//! # What a message does
//!
//! - **Note On** starts a note at any velocity: velocity 0 is a Note On (section 7.4.2).
//!   **Note Off** releases it with its release velocity (section 7.4.1).
//! - **Control Change** reaches the channel note receiver with its top 7 bits, and the
//!   channel's state with all 32 (section 7.4.6). The source note of a Portamento Control and
//!   the channel count of Mono Mode On are those top 7 bits (section 7.4.6.1). Control Change
//!   88 is no velocity prefix (section 7.4.6), and 0, 6, 32, 38 and 98 to 101 change nothing.
//! - **Channel Pressure** and **Pitch Bend** are the channel's, at 32 bits (sections 7.4.10
//!   and 7.4.11).
//! - **Registered Controllers** 0 to 5, and Relative ones, set the channel's state (sections
//!   7.4.7 and 7.4.8), and stay until set again (MIDI 1.0 Detailed Specification 4.2.1). RPN
//!   00/03 and 00/04 keep the selected tuning program and bank; what they select is the MIDI
//!   Tuning Standard's, which is not here. RPN 00/07 is the per-note sensitivity (section
//!   7.4.13).
//! - **Assignable Controllers** of bank 120, and Relative ones, are SoundFont's NRPN messages
//!   and are kept as the channel's ([`soundfont_nrpn`]). Others
//!   change nothing.
//! - **Per-note messages** reach the notes of their number ([`per_note`](crate::per_note)):
//!   Poly Pressure (section 7.4.3), the per-note controllers, of which a number the
//!   specification reserves moves no note (section 7.4.4), and Per-Note Management (section
//!   7.4.5).
//! - **A note whose sound moved away** (the `from` of a Retarget or Retrigger) follows its
//!   number's per-note values as a tail does, until [`end`](Receiver::end) or a Detach
//!   (section 7.4.5). The caller ends it when nothing of it sounds.
//! - **Reset All Controllers** (RP-015; Appendix B.2) lifts the pedals, returns the channel's
//!   state and sets each stored Poly Pressure to 0, and leaves the other per-note values.
//!
//! # Pitch
//!
//! A sounding note's pitch ([`pitch`](Receiver::pitch)) is its own pitch plus its channel's
//! ([`channel_pitch`](Receiver::channel_pitch): the Pitch Bend over its sensitivity, the
//! Channel Tuning, the Master Tuning and the Pitch Control). Its own pitch is the Attribute Pitch 7.9 of its Note On, else the Pitch
//! 7.25 its number was told, else its key moved by its tuning, offset by the Per-Note Pitch
//! Bend (section 7.4.15). An [`Event::PerNote`] says when a note's own pitch moves, and an
//! [`Event::ChannelPitch`] when its channel's does.
//!
//! # Building on it
//!
//! - **Tuning** (the MIDI Tuning Standard, Scale/Octave Tuning):
//!   [`receive_tuned`](Receiver::receive_tuned) takes how far each key sounds from equal
//!   temperament, asked when a note starts, and [`retune`](Receiver::retune) moves a sounding
//!   one. The tuning program and bank are in the channel's [`ControllerState`].
//! - **Master Tuning** (CA-025) is a device's, and arrives by no channel message: whatever
//!   keeps the Master settings gives it with [`set_master_tuning`](Receiver::set_master_tuning),
//!   with the channels it moves, and it is part of their
//!   [`channel_pitch`](Receiver::channel_pitch).
//! - **A Channel that ignores a message** (a General MIDI Rhythm Channel): its layer does not
//!   pass the message here, and says so of a Note Off
//!   ([`receive_ignored_note_off`](Receiver::receive_ignored_note_off)). For a note that takes no Note Off,
//!   it calls [`release`](Receiver::release) and [`end`](Receiver::end) when its sound is
//!   over. A System On is [`reset`](Receiver::reset).
//! - **MPE**: the notes of a zone are started and ended here for their pedals and releases,
//!   and take their pitch, pressure and timbre from the MPE receiver.
//!
//! # Capacity
//!
//! [`Receiver::new`] sizes it, and nothing allocates after that. The channel note receiver
//! keeps [`Config::channel_notes`]'s count of notes, and the per-note state, a few hundred KiB,
//! keeps [`LIVE_NOTES`](crate::per_note::LIVE_NOTES) of each number: an older one no longer
//! follows its number's controllers, and [`pitch`](Receiver::pitch) is `None` for it.
//!
//! ```
//! use core::num::NonZeroUsize;
//! use tutti_ump::Group;
//! use tutti_ump::controller_state::InitialValues;
//! use tutti_ump::midi1::channel_voice::NoteNumber;
//! use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
//! use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
//! use tutti_ump::receiver::{Config, Receiver};
//! use tutti_units::{Cents, Semitones};
//!
//! let config = Config::new(
//!     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
//!     InitialValues {
//!         volume: U7::new(100).unwrap(),
//!         pan: U7::new(64).unwrap(),
//!         expression: U7::MAX,
//!         reverb_send: U7::new(40).unwrap(),
//!         chorus_send: U7::MIN,
//!         bend_range: Semitones::new(2.0),
//!         modulation_range: Cents::new(50.0),
//!     },
//!     Semitones::new(48.0),
//! );
//! let mut receiver = Receiver::<u32>::new(Group::MIN, config);
//! let channel = MidiChannel::MIN;
//! let key = NoteNumber::new(60).unwrap();
//! let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
//! assert_eq!(receiver.receive(channel, on, 1, |_| None).note, Some(1));
//! let bend = ChannelVoice::PitchBend(BendValue::MAX);
//! receiver.receive(channel, bend, 2, |_| None);
//! assert_eq!(receiver.pitch(1), Some(Semitones::new(62.0)));
//! ```

use alloc::vec::Vec;

use tutti_midi_set::Set;
use tutti_midi1::channel_mode::Mode;
use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::{ControllerNumber, Stop};
use tutti_midi1::parameter_number::{DataEntry, DataStep, Nrpn, Rpn};
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_units::{Bipolar, Losses, Normalized, RoundFrom, Semitones};

use crate::controller_state::{Changed, ControllerState, InitialValues};
use crate::function_block::GroupsSpanned;
use crate::midi2::{Attribute, ChannelVoice, ControlValue, Velocity};
use crate::per_note::{MAX_EVENTS, NoteEvent, PerNoteState, sensitivity_data};
use crate::soundfont_nrpn::{self, Selector};
use crate::translation::{Translator, TranslatorChannel};
use crate::{Address, Group, Message, Ump};

/// The pedals and switches, CC 64 to 69, whose positions the channel note receiver keeps.
const SWITCHES: [ControllerNumber; 6] = [
    ControllerNumber::DAMPER_PEDAL,
    ControllerNumber::PORTAMENTO_ON_OFF,
    ControllerNumber::SOSTENUTO,
    ControllerNumber::SOFT_PEDAL,
    ControllerNumber::LEGATO_FOOTSWITCH,
    ControllerNumber::HOLD_2,
];

/// What a Note On or Note Off says of its note beside the Note Number (sections 7.4.1 and
/// 7.4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteData {
    /// The 16-bit velocity.
    pub velocity: Velocity,
    /// The attribute type and data (section 7.4.14).
    pub attribute: Attribute,
}

/// What a [`Receiver`] is built with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// The channel note receiver's: its capacity, Basic Channels, mono and pedals.
    pub channel_notes: midi1::Config,
    /// What each channel's controllers start with.
    pub initial_values: InitialValues,
    /// How far a full Per-Note Pitch Bend reaches until RPN 00/07 says otherwise (section
    /// 7.4.13 gives no default).
    pub per_note_bend_range: Semitones,
}

impl Config {
    /// The configuration of those three values.
    #[must_use]
    pub const fn new(
        channel_notes: midi1::Config,
        initial_values: InitialValues,
        per_note_bend_range: Semitones,
    ) -> Self {
        Self {
            channel_notes,
            initial_values,
            per_note_bend_range,
        }
    }

    /// The most events one call of a [`Receiver`] built with this reports: the channel note
    /// receiver's ([`midi1::receiver::Config::max_events`](crate::midi1::receiver::Config::max_events)),
    /// a channel pitch and the per-note state's ([`MAX_EVENTS`]). A caller that copies the
    /// events out can size its buffer with it.
    #[must_use]
    pub const fn max_events(&self) -> usize {
        self.channel_notes.max_events() + 1 + MAX_EVENTS
    }
}

/// What the caller is to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// What the channel note receiver says: start, move, release or stop a note.
    Note(midi1::Event<Id, NoteData>),
    /// A per-note value of a note: a [`NoteEvent::Control`] or a [`NoteEvent::Reset`]. A
    /// [`NoteControl::Pitch`](crate::per_note::NoteControl::Pitch) is the note's own pitch,
    /// without its channel's. The values a note starts with follow its start.
    PerNote(NoteEvent<Id>),
    /// Every note of `channel` sounds `pitch` away from its own.
    ChannelPitch {
        /// The channel.
        channel: MidiChannel,
        /// The Pitch Bend over its sensitivity, the Channel Tuning, the Master Tuning and
        /// the Pitch Control.
        pitch: Semitones,
    },
}

/// What a message did.
#[derive(Debug, PartialEq)]
pub struct Received<'a, Id> {
    /// The strike a Note On started or a Note Off ended, or `None` when the message was for no
    /// note.
    pub note: Option<Id>,
    /// What to do, in order.
    pub events: &'a [Event<Id>],
}

/// The per-note state and what a call reports.
#[derive(Debug)]
struct Output<Id> {
    /// Sized for one Group, which it keeps as the first: the receiver is one Group's.
    per_note: PerNoteState<Id>,
    out: Vec<Event<Id>>,
}

impl<Id: Copy + Eq> Output<Id> {
    fn end(&mut self, channel: MidiChannel, id: Id) -> bool {
        let address = Address::from(channel);
        let Some(number) = self.per_note.note_number(address, id) else {
            return false;
        };
        self.per_note.end(address, number, id);
        true
    }

    fn per_note(&mut self, events: impl Fn(&mut PerNoteState<Id>) -> &[NoteEvent<Id>]) {
        let events = events(&mut self.per_note);
        self.out.extend(
            events
                .iter()
                .filter(|event| !matches!(event, NoteEvent::Started { .. }))
                .map(|&event| Event::PerNote(event)),
        );
    }

    /// Reports the channel note receiver's `events` of a message read on `channel`, and keeps
    /// the per-note state to the notes they leave sounding.
    fn notes(
        &mut self,
        channel: MidiChannel,
        events: &[midi1::Event<Id, NoteData>],
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        let address = Address::from(channel);
        // Several notes may move to one, which starts once.
        let mut started = None;
        for &event in events {
            self.out.push(Event::Note(event));
            let note = match event {
                midi1::Event::Start(note) => note,
                // What `from` sounded may still be fading: it follows its number until the
                // caller ends it (section 7.4.5). It has no sound to lose track of.
                midi1::Event::Retarget { from, to } | midi1::Event::Retrigger { from, to } => {
                    self.per_note.release(address, from);
                    to
                }
                midi1::Event::Release { id, .. } => {
                    self.per_note.release(address, id);
                    continue;
                }
                midi1::Event::Stop(id) => {
                    // A full receiver may stop a note of another channel.
                    if !self.end(channel, id) {
                        MidiChannel::all().any(|channel| self.end(channel, id));
                    }
                    continue;
                }
                midi1::Event::Recapture(_) => continue,
            };
            if started != Some(note.id) {
                started = Some(note.id);
                // A key that returns is the same strike: it is kept once.
                self.per_note.end(address, note.key, note.id);
                let offset = tuning(note.channel, note.key);
                self.per_note(|state| {
                    state.start_tuned(address, note.key, note.velocity.attribute, offset, note.id)
                });
            }
        }
    }
}

/// What a [`Receiver`] has been told that outlives its notes, as
/// [`checkpoint`](Receiver::checkpoint) takes it: each channel's
/// [`ControllerState`], pedals, switches, mode and Per-Note Pitch Bend sensitivity, the Master
/// Tuning, the Pitch Control, and where each channel's MIDI 1.0 input stands (the RPN or NRPN
/// selected, a Data Entry half sent, the Bank Select, the velocity prefix and SoundFont's NRPN
/// selection). No note's own value is in it. Its size is fixed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Checkpoint {
    notes: midi1::Checkpoint,
    channels: [ControllerState; 16],
    master_tuning: Semitones,
    master_tuned: Set<MidiChannel>,
    pitch_control: [Semitones; 16],
    parser: ParserState,
    per_note_bend_ranges: [Semitones; 16],
}

/// Where the MIDI 1.0 input of a Group's 16 Channels stands, as
/// [`parser_state`](Receiver::parser_state) reads it: the RPN or NRPN selected, a Data Entry half
/// sent, the Bank Select, the velocity prefix and SoundFont's NRPN selection. It is what a later
/// message of that stream means that no message of a [`chase`](Receiver::chase) says, so a fresh
/// receiver that is to read the same stream on from here is given both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParserState {
    translator: [TranslatorChannel; 16],
    soundfont: [Selector; 16],
}

/// The receiver of one Group's channel notes, over the caller's note id `Id`. See the module
/// docs.
#[derive(Debug)]
pub struct Receiver<Id> {
    group: Group,
    config: Config,
    notes: midi1::Receiver<Id, NoteData>,
    channels: [ControllerState; 16],
    /// The Master Tuning, and the channels it moves.
    master_tuning: Semitones,
    master_tuned: Set<MidiChannel>,
    /// What a controller routed to Pitch Control adds to each channel's pitch.
    pitch_control: [Semitones; 16],
    /// The RPN sequences and velocity prefixes of MIDI 1.0 input.
    translator: Translator,
    /// The SoundFont NRPN selection of each channel of MIDI 1.0 input.
    soundfont: [Selector; 16],
    output: Output<Id>,
}

impl<Id: Copy + Eq> Clone for Receiver<Id> {
    /// A copy with the original's room: a derived clone would shrink it, and a message would
    /// then allocate.
    fn clone(&self) -> Self {
        Self {
            group: self.group,
            config: self.config,
            notes: self.notes.clone(),
            channels: self.channels,
            master_tuning: self.master_tuning,
            master_tuned: self.master_tuned,
            pitch_control: self.pitch_control,
            translator: self.translator.clone(),
            soundfont: self.soundfont,
            output: Output {
                per_note: self.output.per_note.clone(),
                out: Vec::with_capacity(self.output.out.capacity()),
            },
        }
    }
}

impl<Id: Copy + Eq> Receiver<Id> {
    /// The most messages [`chase`](Self::chase) writes: for each channel its
    /// [`ControllerState`]'s, which count the pedals and switches, two Mode messages, a
    /// Portamento Control and the Per-Note Pitch Bend Sensitivity.
    pub const CHASE_MESSAGES: usize = 16 * (ControllerState::CHASE_MESSAGES + 4);

    /// A receiver of `group`'s channels built with `config`. Allocates; nothing else does.
    #[must_use]
    pub fn new(group: Group, config: Config) -> Self {
        Self {
            group,
            config,
            notes: midi1::Receiver::new(config.channel_notes),
            channels: [ControllerState::new(config.initial_values); 16],
            master_tuning: Semitones::new(0.0),
            master_tuned: Set::from_iter(MidiChannel::all()),
            pitch_control: [Semitones::new(0.0); 16],
            translator: Translator::new(),
            soundfont: [Selector::NONE; 16],
            output: Output {
                per_note: PerNoteState::new(GroupsSpanned::MIN, config.per_note_bend_range),
                out: Vec::with_capacity(config.max_events()),
            },
        }
    }

    /// Returns what it was built with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
    }

    /// Reads a MIDI 1.0 Channel Voice message of `channel` as MIDI 2.0 by the Default
    /// Translation (M2-104 Appendix D.3), for [`receive`](Self::receive): a Note On at
    /// velocity 0 is a Note Off, and a Control Change 88 prefixes the next velocity. `None`
    /// for a message that is part of a sequence not yet complete.
    ///
    /// A registered parameter is complete at its Data Entry MSB, and again at its LSB, and a
    /// Data Increment or Decrement (RP-018) of one the channel keeps comes back as the value it
    /// makes.
    ///
    /// An NRPN of bank 120 is read as SoundFont 2.04 section 9.6 has it
    /// ([`soundfont_nrpn`]), which is not as the Default Translation
    /// has it: the Assignable Controller comes at the Data Entry MSB alone, with the LSB sent
    /// before it.
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: channel_voice::Message,
    ) -> Option<ChannelVoice> {
        let address = Address {
            group: self.group,
            channel,
        };
        let mut entry = false;
        let mut generator = None;
        if let channel_voice::Message::ControlChange { controller, value } = message {
            generator = self.soundfont[channel.index()]
                .control_change(controller, value)
                .map(|(index, data)| ChannelVoice::AssignableController {
                    controller: Nrpn::new(soundfont_nrpn::BANK, index),
                    value: ControlValue::from(data),
                });
        }
        if let channel_voice::Message::ControlChange { controller, .. } = message {
            entry = controller == ControllerNumber::DATA_ENTRY_MSB;
            if let Some(step) = DataStep::from_controller(controller)
                && let Some(rpn) = self.translator.selected_registered(address)
                && let Some(read) = self.notes.voice_channel(channel)
                && let Some(data) = self.channels[read.index()].step_data(rpn, step)
            {
                return Some(ChannelVoice::RegisteredController {
                    controller: rpn,
                    value: ControlValue::from(data),
                });
            }
        }
        let packet = Ump::from(Message::Midi1ChannelVoice(address, message));
        let mut packet = self.translator.push(packet);
        if entry && (self.translator.selected_registered(address).is_some() || generator.is_some())
        {
            packet = packet.or_else(|| self.translator.flush_channel(address));
        }
        let translated = packet.and_then(|packet| match packet.decode() {
            Ok(Message::Midi2ChannelVoice(_, voice)) => Some(voice),
            _ => None,
        });
        // SoundFont's Data Entry is read by its own rule, not by the Default Translation's.
        generator.or(translated.filter(|voice| {
            !matches!(voice, ChannelVoice::AssignableController { controller, .. }
                if controller.bank() == soundfont_nrpn::BANK)
        }))
    }

    /// Reads one Channel Voice message of `channel`, a Note On as the strike `id`. `choose` is
    /// asked which key sounds next at a Note Off on a Mono channel with other keys down, as in
    /// [`midi1::receiver::Receiver::note_off`](crate::midi1::receiver::Receiver::note_off).
    /// Every key is in equal temperament.
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Received<'_, Id> {
        self.receive_tuned(channel, message, id, |_, _| Semitones::new(0.0), choose)
    }

    /// [`receive`](Self::receive) for keys that `tuning` moves: it says how far `key` of
    /// `channel` sounds from equal temperament, and is asked when a note starts.
    pub fn receive_tuned(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        tuning: impl Fn(MidiChannel, NoteNumber) -> Semitones,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Received<'_, Id> {
        self.output.out.clear();
        let note = match self.notes.voice_channel(channel) {
            // A Mode message is read on the Basic Channel alone, whatever Omni says (p. 20).
            _ if matches!(message, ChannelVoice::ControlChange { controller, .. }
                if controller.is_channel_mode()) =>
            {
                if let ChannelVoice::ControlChange { controller, value } = message
                    && self.is_basic(channel)
                {
                    self.mode_message(channel, controller, value, &tuning);
                }
                None
            }
            Some(read) => self.voice_message(channel, read, message, id, &tuning, choose),
            None => None,
        };
        Received {
            note,
            events: &self.output.out,
        }
    }

    /// Returns what Control Change `controller` sets on `channel` to what `initial_values`
    /// start a Channel with
    /// ([`ControllerState::reset_controller`](crate::controller_state::ControllerState::reset_controller)):
    /// a pedal or switch is lifted, releasing what it alone had down. For a layer that returns
    /// one controller to its default, as General MIDI 2 does. Portamento Control, a note's
    /// source, and the Channel Mode messages have no default and change nothing.
    pub fn reset_controller(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        initial_values: InitialValues,
        tuning: impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) -> &[Event<Id>] {
        self.output.out.clear();
        if controller != ControllerNumber::PORTAMENTO_CONTROL
            && !controller.is_channel_mode()
            && let Some(read) = self.notes.voice_channel(channel)
        {
            // Every pedal and switch starts off.
            let events = self.notes.control_change(channel, controller, U7::MIN);
            self.output.notes(read, events, &tuning);
            self.channels[read.index()].reset_controller(controller, initial_values);
        }
        &self.output.out
    }

    /// The tuning of the key note `id` sounds moved: it is now `tuning` from equal
    /// temperament. A bent note is told its new pitch; [`pitch`](Self::pitch) says it for any.
    pub fn retune(&mut self, id: Id, tuning: Semitones) -> &[Event<Id>] {
        self.output.out.clear();
        if let Some((address, number)) = self.locate(id) {
            self.output
                .per_note(|state| state.retune(address, number, id, tuning));
        }
        &self.output.out
    }

    /// The Master Tuning is now `tuning` from A440 (CA-025: the sum of Master Fine and Coarse
    /// Tuning) and moves the notes of `channels`. A Channel of a key-based instrument is left
    /// out, for its keys are not pitches (CA-025 asks that the message not shift MIDI notes
    /// there). Says the [`Event::ChannelPitch`] of each channel of `channels`, and of each
    /// that a tuning no longer moves.
    pub fn set_master_tuning(
        &mut self,
        tuning: Semitones,
        channels: Set<MidiChannel>,
    ) -> &[Event<Id>] {
        self.output.out.clear();
        let (before, tuned) = (self.master_tuning, self.master_tuned);
        self.master_tuning = tuning;
        self.master_tuned = channels;
        for channel in MidiChannel::all() {
            let left = tuned.contains(channel) && before != Semitones::new(0.0);
            if channels.contains(channel) || left {
                self.channel_pitch_moved(channel);
            }
        }
        &self.output.out
    }

    /// The notes of `channel` now sound `pitch` further from their own: what a controller
    /// routed to Pitch Control adds (CA-022, Controller Destination Setting). Which
    /// controller, and how far it reaches, is its layer's, which gives the sum here; it is
    /// part of the [`channel_pitch`](Self::channel_pitch). Says the [`Event::ChannelPitch`].
    pub fn set_pitch_control(&mut self, channel: MidiChannel, pitch: Semitones) -> &[Event<Id>] {
        self.output.out.clear();
        self.pitch_control[channel.index()] = pitch;
        self.channel_pitch_moved(channel);
        &self.output.out
    }

    /// What [`set_pitch_control`](Self::set_pitch_control) last gave `channel`: 0 until then.
    #[must_use]
    pub fn pitch_control(&self, channel: MidiChannel) -> Semitones {
        self.pitch_control[channel.index()]
    }

    /// The Master Tuning that moves the notes of `channel`
    /// ([`set_master_tuning`](Self::set_master_tuning)): 0 until it is set, and on a channel it
    /// does not move.
    #[must_use]
    pub fn master_tuning(&self, channel: MidiChannel) -> Semitones {
        if self.master_tuned.contains(channel) {
            self.master_tuning
        } else {
            Semitones::new(0.0)
        }
    }

    /// The caller ends note `id` by a rule of its own, as
    /// [`midi1::receiver::Receiver::release`](crate::midi1::receiver::Receiver::release): no
    /// pedal keeps it and its key counts as up. It still sounds until [`end`](Self::end).
    pub fn release(&mut self, id: Id) {
        self.notes.release(id);
        if let Some((address, _)) = self.locate(id) {
            self.output.per_note.release(address, id);
        }
    }

    /// The sound of note `id` is fading by a rule of the caller's own: the note rules see no
    /// sound of it, as after [`end`](Self::end), so no later note takes it over and no
    /// Portamento Control moves it, and it follows its number's per-note values until
    /// [`end`](Self::end) (section 7.4.5). All Sound Off still stops it until then, and
    /// the caller must call `end` when the sound ends: one never ended is counted in
    /// [`losses`](Self::losses) when it is forgotten for a newer one. A key that is still down
    /// stays down; [`release`](Self::release) it first for no pedal to keep it.
    pub fn fade(&mut self, id: Id) {
        if let Some((address, _)) = self.locate(id) {
            self.output.per_note.release(address, id);
        }
        self.notes.fade(id);
    }

    /// A Note Off of `key` on `channel` that the caller does not pass to
    /// [`receive`](Self::receive) (a General MIDI Rhythm Channel ignores it): the note goes on
    /// as before. Its Note Off has come all the same, so losing the oldest note of the number
    /// to a later strike's room is no loss (section 7.4.5).
    pub fn receive_ignored_note_off(&mut self, channel: MidiChannel, key: NoteNumber) {
        if let Some(read) = self.notes.voice_channel(channel) {
            self.output.per_note.note_off(Address::from(read), key);
        }
    }

    /// The sound of note `id` has ended: its voices are gone, and nothing reaches it from
    /// here. A key that is still down stays down, with no sound. Call it for the `from` of a
    /// Retarget or Retrigger too, once nothing of it sounds.
    pub fn end(&mut self, id: Id) {
        if let Some((address, number)) = self.locate(id) {
            self.output.per_note.end(address, number, id);
        }
        self.notes.end(id);
    }

    /// The damper of `channel` takes its releasing notes again, as
    /// [`midi1::receiver::Receiver::recapture`](crate::midi1::receiver::Receiver::recapture).
    pub fn recapture(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.output.out.clear();
        let read = self.notes.voice_channel(channel).unwrap_or(channel);
        let events = self.notes.recapture(channel);
        self.output.notes(read, events, &|_, _| Semitones::new(0.0));
        &self.output.out
    }

    /// No Note Off ends note `id` from here on, as
    /// [`midi1::receiver::Receiver::ignore_note_off`](crate::midi1::receiver::Receiver::ignore_note_off).
    pub fn ignore_note_off(&mut self, id: Id) {
        self.notes.ignore_note_off(id);
    }

    /// Puts the Basic Channel of `channel` in Mono or in Poly with no All Notes Off, as
    /// [`midi1::receiver::Receiver::set_mono`](crate::midi1::receiver::Receiver::set_mono).
    pub fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        self.notes.set_mono(channel, mono);
    }

    /// The controllers of `channel` are as a fresh receiver with `initial_values` has them,
    /// whatever [`Config::initial_values`] says: for a layer that returns a device to a status.
    /// The notes, pedals, modes and per-note values stay. [`chase`](Self::chase) still writes
    /// the difference from a fresh receiver of this configuration.
    pub fn reset_channel(&mut self, channel: MidiChannel, initial_values: InitialValues) {
        self.channels[channel.index()] = ControllerState::new(initial_values);
    }

    /// Returns the controllers of `channel` as Reset All Controllers does (RP-015), and sets
    /// each stored Poly Pressure to 0, leaving the pedals and switches (their values too) and
    /// the notes: for a Channel whose pedals are another's to lift, as a Member Channel of an
    /// MPE zone is.
    pub fn reset_controllers(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.output.out.clear();
        // A pedal that stays down keeps the value it was told.
        let index = channel.index();
        let switches =
            SWITCHES.map(|controller| (controller, self.channels[index].controller(controller)));
        self.reset_values(channel);
        for (controller, value) in switches {
            self.channels[index].control(controller, value);
        }
        &self.output.out
    }

    /// Stops every note of `channel` and returns everything the channel was told to what
    /// [`new`](Self::new) gave, its pedals, mode, controllers and per-note values, as
    /// [`midi1::receiver::Receiver::clear_channel`](crate::midi1::receiver::Receiver::clear_channel)
    /// does of the notes. Each sounding note is a
    /// [`Stop`](crate::midi1::receiver::Event::Stop), and the channel's pitch follows. The
    /// Master Tuning, which is the device's, stays.
    pub fn clear_channel(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.output.out.clear();
        let address = Address::from(channel);
        let events = self.notes.clear_channel(channel);
        self.output
            .notes(channel, events, &|_, _| Semitones::new(0.0));
        self.output.per_note.clear_channel(address);
        self.channels[channel.index()] = ControllerState::new(self.config.initial_values);
        self.pitch_control[channel.index()] = Semitones::new(0.0);
        self.channel_pitch_moved(channel);
        &self.output.out
    }

    /// Tells `to` what `from` has been told apart from its notes: its
    /// [`ControllerState`], the tuning selection and SoundFont's NRPN values among it, and each
    /// pedal and switch (CC 64 to 69) down or up as `from` has it. A lifted one releases what it
    /// alone had down on `to`, and a Sostenuto pressed here catches the keys down on `to`. For a
    /// layer that makes `to` one instrument with `from`, as an MPE zone does a Channel that
    /// enters it. `tuning` is as in [`receive_tuned`](Self::receive_tuned).
    ///
    /// Not copied: the notes, the modes, the source a Portamento Control named, the per-note
    /// values with the Per-Note Pitch Bend's sensitivity (RPN 00/07), the Master Tuning and the
    /// Pitch Control. With Omni on, one Channel is read for both and nothing changes.
    pub fn copy_channel(
        &mut self,
        from: MidiChannel,
        to: MidiChannel,
        tuning: impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) -> &[Event<Id>] {
        self.output.out.clear();
        if let Some(source) = self.notes.voice_channel(from)
            && let Some(read) = self.notes.voice_channel(to)
            && source != read
        {
            for controller in SWITCHES {
                let down = match controller {
                    ControllerNumber::DAMPER_PEDAL => self.notes.is_damper_down(source),
                    ControllerNumber::PORTAMENTO_ON_OFF => self.notes.is_portamento_on(source),
                    ControllerNumber::SOSTENUTO => self.notes.is_sostenuto_down(source),
                    ControllerNumber::SOFT_PEDAL => self.notes.is_soft_down(source),
                    ControllerNumber::LEGATO_FOOTSWITCH => self.notes.is_legato_on(source),
                    _ => self.notes.is_hold_2_down(source),
                };
                let value = if down { U7::MAX } else { U7::MIN };
                let events = self.notes.control_change(to, controller, value);
                self.output.notes(read, events, &tuning);
            }
            self.channels[read.index()] = self.channels[source.index()];
            self.channel_pitch_moved(read);
        }
        &self.output.out
    }

    /// The registered parameter the MIDI 1.0 input of `channel` has selected, for a layer that
    /// keeps a parameter's value itself and so makes a Data Increment or Decrement of it
    /// before [`translate`](Self::translate) would.
    #[must_use]
    pub fn selected_registered(&self, channel: MidiChannel) -> Option<Rpn> {
        self.translator.selected_registered(Address {
            group: self.group,
            channel,
        })
    }

    /// Turns off every voice of every channel, as
    /// [`midi1::receiver::Receiver::turn_voices_off`](crate::midi1::receiver::Receiver::turn_voices_off)
    /// does of one: what a port whose Active Sensing stopped asks.
    pub fn turn_voices_off(&mut self) -> &[Event<Id>] {
        self.output.out.clear();
        for channel in MidiChannel::all() {
            let events = self.notes.turn_voices_off(channel);
            self.output
                .notes(channel, events, &|_, _| Semitones::new(0.0));
        }
        &self.output.out
    }

    /// Where the MIDI 1.0 input stands, for [`restore_parser_state`](Self::restore_parser_state).
    #[must_use]
    pub fn parser_state(&self) -> ParserState {
        ParserState {
            translator: self.translator.group_channels(self.group),
            soundfont: self.soundfont,
        }
    }

    /// Puts the MIDI 1.0 input where `state` was read, of this receiver or another. No note, value
    /// or [loss](Self::losses) changes, and a Data Entry half that waited here is dropped with the
    /// stream it was of.
    pub fn restore_parser_state(&mut self, state: &ParserState) {
        self.translator
            .set_group_channels(self.group, state.translator);
        self.soundfont = state.soundfont;
    }

    /// What it has been told that outlives its notes, for [`restore`](Self::restore).
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        let Self {
            group,
            config: _,
            notes,
            channels,
            master_tuning,
            master_tuned,
            pitch_control,
            translator,
            soundfont,
            output: Output { per_note, out: _ },
        } = self;
        Checkpoint {
            notes: notes.checkpoint(),
            channels: *channels,
            master_tuning: *master_tuning,
            master_tuned: *master_tuned,
            pitch_control: *pitch_control,
            parser: ParserState {
                translator: translator.group_channels(*group),
                soundfont: *soundfont,
            },
            per_note_bend_ranges: per_note.sensitivities(),
        }
    }

    /// Stops every note and puts the receiver as it was when `checkpoint` was taken, of a
    /// receiver built with the same [`Config`]: for a jump in what is played. Each sounding
    /// note, and each sound still fading, is a [`Stop`](crate::midi1::receiver::Event::Stop),
    /// and every per-note value goes with its note. No other event says what moved: read each
    /// channel's pitch and controllers again. [`losses`](Self::losses) stay. It does not
    /// allocate.
    pub fn restore(&mut self, checkpoint: &Checkpoint) -> &[Event<Id>] {
        let Checkpoint {
            notes,
            channels,
            master_tuning,
            master_tuned,
            pitch_control,
            parser,
            per_note_bend_ranges,
        } = checkpoint;
        self.output.out.clear();
        let stops = self.notes.restore(notes);
        self.output
            .out
            .extend(stops.iter().map(|&event| Event::Note(event)));
        self.channels = *channels;
        self.master_tuning = *master_tuning;
        self.master_tuned = *master_tuned;
        self.pitch_control = *pitch_control;
        self.restore_parser_state(parser);
        self.output.per_note.restore(*per_note_bend_ranges);
        &self.output.out
    }

    /// Forgets every note, key and pedal position, and keeps the modes, the switches, the
    /// channels' state and the per-note values.
    pub fn forget_notes(&mut self) {
        self.notes.forget_notes();
        self.output.per_note.end_all();
    }

    /// Returns to the state [`new`](Self::new) gave, keeping [`losses`](Self::losses).
    pub fn reset(&mut self) {
        self.notes.reset();
        self.channels = [ControllerState::new(self.config.initial_values); 16];
        self.output.per_note.clear();
        self.translator.reset();
        self.soundfont = [Selector::NONE; 16];
        self.master_tuning = Semitones::new(0.0);
        self.master_tuned = Set::from_iter(MidiChannel::all());
        self.pitch_control = [Semitones::new(0.0); 16];
    }

    /// The channel note receiver: the keys that are down, the notes that sound, what keeps
    /// each, the modes, pedals and switches.
    #[must_use]
    pub fn channel_notes(&self) -> &midi1::Receiver<Id, NoteData> {
        &self.notes
    }

    /// What `channel` has been told apart from its notes. With Omni on, only the Basic
    /// Channel's is told anything.
    #[must_use]
    pub fn channel(&self, channel: MidiChannel) -> &ControllerState {
        &self.channels[channel.index()]
    }

    /// How far the notes of `channel` sound from their own pitches: its Pitch Bend over its
    /// sensitivity, its Channel Tuning, the [Master Tuning](Self::master_tuning) and its
    /// [Pitch Control](Self::pitch_control).
    #[must_use]
    pub fn channel_pitch(&self, channel: MidiChannel) -> Semitones {
        let index = channel.index();
        self.channels[index].pitch() + self.pitch_control[index] + self.master_tuning(channel)
    }

    /// The pitch note `id` sounds at, as a note number: its own and its channel's (see the
    /// module docs). `None` for a note that was ended, or that its number no longer keeps.
    #[must_use]
    pub fn pitch(&self, id: Id) -> Option<Semitones> {
        let (address, number) = self.locate(id)?;
        let own = self.output.per_note.pitch(address, number, id)?;
        Some(own.to_semitones() + self.channel_pitch(address.channel))
    }

    /// The pitch of note `id`'s key, as a note number, with no bend and nothing of its
    /// channel's: the pitch the note was told (Registered Per-Note Controller #3, Pitch 7.25,
    /// or Attribute Pitch 7.9), else its Note Number moved by the tuning it was given
    /// ([`receive_tuned`](Self::receive_tuned)). A note's own pitch stands for key and tuning
    /// both, as M2-104 sections 7.4.15.2 and 7.4.15.3 have it override the MIDI Tuning
    /// Standard; a tuning that changes afterwards does not take it back. `None` as
    /// [`pitch`](Self::pitch).
    #[must_use]
    pub fn key_pitch(&self, id: Id) -> Option<Semitones> {
        let (address, number) = self.locate(id)?;
        self.output.per_note.key_pitch(address, number, id)
    }

    /// How far the Per-Note Pitch Bend of note `id` moves it, over its channel's sensitivity
    /// (RPN 00/07): 0 for a note never bent. The pitch a note sounds at is its
    /// [`key_pitch`](Self::key_pitch), this, and its channel's
    /// [`channel_pitch`](Self::channel_pitch). `None` as [`pitch`](Self::pitch).
    #[must_use]
    pub fn per_note_bend(&self, id: Id) -> Option<Semitones> {
        let (address, number) = self.locate(id)?;
        self.output.per_note.per_note_bend(address, number, id)
    }

    /// Writes what the channels have been told, as the MIDI 2.0 messages that tell a fresh
    /// receiver of the same configuration: a Mode message for a mode that moved, each
    /// [`ControllerState`]'s ([`ControllerState::chase`]), a Per-Note Pitch Bend Sensitivity
    /// (RPN 00/07) that is not the configured one, and a waiting Portamento Control. A
    /// pedal or switch (CC 64 to 69) is written as the position the channel notes have it in,
    /// with the value the channel was told where that says the same. At most
    /// [`CHASE_MESSAGES`](Self::CHASE_MESSAGES).
    ///
    /// Not carried: the notes, the keys Sostenuto caught, the controllers that are events, the
    /// per-note values, the key a portamento glides from, and the Master Tuning and Pitch
    /// Control, which are no channel messages.
    pub fn chase(&self, emit: impl FnMut(Ump)) {
        let mono = match self.config.channel_notes.basic_channels {
            midi1::BasicChannels::Each { mono: true } => MidiChannel::all().collect(),
            midi1::BasicChannels::One {
                channel,
                mode: Mode::OmniOnMono | Mode::OmniOffMono,
            } => Set::from([channel]),
            midi1::BasicChannels::Each { mono: false } | midi1::BasicChannels::One { .. } => {
                Set::EMPTY
            }
        };
        self.chase_from(self.config.initial_values, mono, emit);
    }

    /// Writes [`chase`](Self::chase) for a successor whose channels are not as
    /// [`new`](Self::new) leaves them: each [`ControllerState`] has `initial_values`, and the
    /// Basic Channels in `mono` are in Mono, the others in Poly. Omni is as configured. For a
    /// layer that puts a device in a status of its own with
    /// [`reset_channel`](Self::reset_channel) and [`set_mono`](Self::set_mono).
    pub fn chase_from(
        &self,
        initial_values: InitialValues,
        mono: Set<MidiChannel>,
        mut emit: impl FnMut(Ump),
    ) {
        let fresh = ControllerState::new(initial_values);
        let per_note = self.output.per_note.sensitivities();
        for (state, channel) in self.channels.iter().zip(MidiChannel::all()) {
            let address = Address {
                group: self.group,
                channel,
            };
            let mut send =
                |voice: ChannelVoice| emit(Message::Midi2ChannelVoice(address, voice).into());
            if self.is_basic(channel) {
                let mode = |controller: ControllerNumber, value: U7| {
                    send(ChannelVoice::control_change(controller, value.into()));
                };
                self.chase_mode(channel, mono.contains(channel), mode);
            }
            // The pedals and switches go by the position the notes have them in, below.
            state.chase(&fresh, |voice| match voice {
                ChannelVoice::ControlChange { controller, .. }
                    if SWITCHES.contains(&controller) => {}
                voice => send(voice),
            });
            for (on, controller) in [
                (
                    self.notes.is_damper_down(channel),
                    ControllerNumber::DAMPER_PEDAL,
                ),
                (
                    self.notes.is_portamento_on(channel),
                    ControllerNumber::PORTAMENTO_ON_OFF,
                ),
                (
                    self.notes.is_sostenuto_down(channel),
                    ControllerNumber::SOSTENUTO,
                ),
                (
                    self.notes.is_soft_down(channel),
                    ControllerNumber::SOFT_PEDAL,
                ),
                (self.notes.is_hold_2_down(channel), ControllerNumber::HOLD_2),
                (
                    self.notes.is_legato_on(channel),
                    ControllerNumber::LEGATO_FOOTSWITCH,
                ),
            ] {
                let told = state.controller(controller);
                let value = match (on, told.is_on()) {
                    (true, false) => ControlValue::MAX,
                    (false, false) if told == fresh.controller(controller) => continue,
                    (false, true) => continue,
                    _ => told,
                };
                send(ChannelVoice::control_change(controller, value));
            }
            let range = per_note[channel.index()];
            if range != self.config.per_note_bend_range {
                send(ChannelVoice::RegisteredController {
                    controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                    value: sensitivity_data(range),
                });
            }
            if let Some(key) = self.notes.portamento_source(channel) {
                let value = U7::masked(key.get()).into();
                send(ChannelVoice::control_change(
                    ControllerNumber::PORTAMENTO_CONTROL,
                    value,
                ));
            }
        }
    }

    /// What was [evicted](Losses::evicted) from a full channel note receiver or per-note
    /// table, and the Data Entry messages of MIDI 1.0 input that were lost.
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut losses = self.notes.losses();
        losses += self.output.per_note.losses();
        losses += self.translator.dropped();
        losses
    }

    /// The Mode messages that move a successor's `channel`, in Mono when `was_mono`, to this
    /// one's mode.
    fn chase_mode(
        &self,
        channel: MidiChannel,
        was_mono: bool,
        mut send: impl FnMut(ControllerNumber, U7),
    ) {
        let omni = match self.config.channel_notes.basic_channels {
            midi1::BasicChannels::Each { .. } => false,
            midi1::BasicChannels::One { mode, .. } => mode.is_omni_on(),
        };
        let mode = self.notes.mode(channel);
        if mode.is_omni_on() != omni {
            let controller = if mode.is_omni_on() {
                ControllerNumber::OMNI_MODE_ON
            } else {
                ControllerNumber::OMNI_MODE_OFF
            };
            send(controller, U7::MIN);
        }
        let is_mono = matches!(mode, Mode::OmniOnMono | Mode::OmniOffMono);
        if is_mono != was_mono {
            if is_mono {
                send(
                    ControllerNumber::MONO_MODE_ON,
                    const { U7::new(1).unwrap() },
                );
            } else {
                send(ControllerNumber::POLY_MODE_ON, U7::MIN);
            }
        }
    }

    fn is_basic(&self, channel: MidiChannel) -> bool {
        match self.config.channel_notes.basic_channels {
            midi1::BasicChannels::Each { .. } => true,
            midi1::BasicChannels::One { channel: basic, .. } => channel == basic,
        }
    }

    /// The address and Note Number of the note `id`: of a note that sounds from the channel
    /// note receiver, else from the per-note state, which keeps the tail of a note the
    /// receiver has made room by forgetting.
    fn locate(&self, id: Id) -> Option<(Address, NoteNumber)> {
        if let Some((_, channel, number)) = self.notes.sounding_notes().find(|note| note.0 == id) {
            return Some((Address::from(channel), number));
        }
        MidiChannel::all().find_map(|channel| {
            let address = Address::from(channel);
            let number = self.output.per_note.note_number(address, id)?;
            Some((address, number))
        })
    }

    /// A Channel Mode message (Control Changes 120 to 127) on the Basic Channel `channel`.
    fn mode_message(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: ControlValue,
        tuning: &impl Fn(MidiChannel, NoteNumber) -> Semitones,
    ) {
        // Read before the message can move the mode.
        let omni = self.notes.is_omni_on(channel);
        let address = Address::from(channel);
        let events = self
            .notes
            .control_change(channel, controller, value.to_u7());
        self.output.notes(channel, events, tuning);
        match controller.stop() {
            // Every sound of the channel is over, a tail's too.
            Some(Stop::Cut) => self.output.per_note.end_channel(address),
            // A key that All Notes Off lifted has had its Note Off, though a pedal keeps the
            // note.
            Some(Stop::Release) => {
                let notes = &self.notes;
                self.output.per_note.release_unless(address, |id| {
                    notes.keys_down(channel).any(|key| key.id == id)
                });
            }
            None => {}
        }
        if controller == ControllerNumber::RESET_ALL_CONTROLLERS && !omni {
            self.reset_values(channel);
        }
    }

    /// The part of Reset All Controllers that is the channel's state and not its notes'.
    fn reset_values(&mut self, channel: MidiChannel) {
        self.channels[channel.index()].reset_all_controllers();
        self.channel_pitch_moved(channel);
        self.output
            .per_note(|state| state.reset_pressure(Address::from(channel)));
    }

    /// A Channel Voice message on `channel` that is read as `read`'s.
    fn voice_message(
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
                let received = self.notes.note_on(channel, note, data, id);
                self.output.notes(read, received.events, tuning);
                return received.note;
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
                let received = self.notes.note_off(channel, note, data, choose);
                // Before the events: a key that returns is started anew.
                if let Some(ended) = received.note {
                    self.output.per_note.release(address, ended);
                }
                self.output.notes(read, received.events, tuning);
                return received.note;
            }
            ChannelVoice::ControlChange { controller, value } => {
                let events = self
                    .notes
                    .control_change(channel, controller, value.to_u7());
                self.output.notes(read, events, tuning);
                self.channels[index].control(controller, value);
            }
            ChannelVoice::ChannelPressure(value) => {
                self.channels[index].set_pressure(Normalized::round_from(value));
            }
            ChannelVoice::PitchBend(value) => {
                self.channels[index].set_wheel(Bipolar::round_from(value));
                self.channel_pitch_moved(read);
            }
            // RPN 00/07 is the per-note state's.
            ChannelVoice::RegisteredController { controller, .. }
            | ChannelVoice::RelativeRegisteredController { controller, .. }
                if controller == Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND =>
            {
                self.output
                    .per_note(|state| state.receive(address, message));
            }
            ChannelVoice::RegisteredController { controller, value } => {
                self.registered(read, controller, value);
            }
            ChannelVoice::RelativeRegisteredController { controller, data } => {
                // A parameter the channel keeps no value of has nothing to add to.
                if let Some(value) = self.channels[index].relative_value(controller, data) {
                    self.registered(read, controller, value);
                }
            }
            ChannelVoice::RegisteredPerNoteController { .. }
            | ChannelVoice::AssignablePerNoteController { .. }
            | ChannelVoice::PerNotePitchBend { .. }
            | ChannelVoice::PolyPressure { .. }
            | ChannelVoice::PerNoteManagement { .. } => {
                self.output
                    .per_note(|state| state.receive(address, message));
            }
            // The state keeps SoundFont's; the others have no function of their own here.
            ChannelVoice::AssignableController { controller, value } => {
                self.channels[index].set_assignable(controller, value);
            }
            ChannelVoice::RelativeAssignableController { controller, data } => {
                if let Some(value) = self.channels[index].relative_assignable(controller, data) {
                    self.channels[index].set_assignable(controller, value);
                }
            }
            // The program is the instrument's.
            ChannelVoice::ProgramChange { .. } => {}
        }
        None
    }

    /// Registered Controller `rpn` of `channel` took `value`.
    fn registered(&mut self, channel: MidiChannel, rpn: Rpn, value: ControlValue) {
        let data = DataEntry::from(value);
        let state = &mut self.channels[channel.index()];
        match rpn {
            // The number is the top 7 bits (section 7.4.7.1).
            Rpn::TUNING_PROGRAM_SELECT => state.set_tuning_program(data.msb()),
            Rpn::TUNING_BANK_SELECT => state.set_tuning_bank(data.msb()),
            _ => {
                if state.set_registered(rpn, data) == Some(Changed::Pitch) {
                    self.channel_pitch_moved(channel);
                }
            }
        }
    }

    fn channel_pitch_moved(&mut self, channel: MidiChannel) {
        let pitch = self.channel_pitch(channel);
        self.output.out.push(Event::ChannelPitch { channel, pitch });
    }
}
