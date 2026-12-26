//! Keeps track of which notes are sounding and at what pitch, from the messages of one Group.
//!
//! A keyboard sends a message when a key goes down (*Note On*) and another when it comes up (*Note
//! Off*), each with a *velocity*, how hard. Each message names a *channel*, one of 16 parts such as
//! piano or bass, within a *Group*, one of 16 separate streams on one connection. Later messages
//! bend the pitch, press a pedal or move a knob. A [`Receiver`] reads them all and tells you which
//! notes to start, change and stop. It makes no sound.
//!
//! It speaks the MIDI 2.0 Protocol (M2-104 section 7.4), with the MIDI 1.0 rules for notes. MIDI
//! 1.0 messages go through [`translate`](Receiver::translate) first, which feeds a [`Translator`].
//! One receiver serves one Group (section 2.1.2), and you give it only that Group's messages.
//!
//! # Quick start
//!
//! Play middle C, then bend it all the way up:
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
//! // Room for 16 notes, the channel settings at the start, and how far one note can bend.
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
//!
//! // Note 60 is middle C. You pick the id, here 1, to know this note by.
//! let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
//! assert_eq!(receiver.receive(channel, on, 1, |_| None).note, Some(1));
//!
//! // The channel bends by up to 2 semitones, so the note is now 62.
//! let bend = ChannelVoice::PitchBend(BendValue::MAX);
//! receiver.receive(channel, bend, 2, |_| None);
//! assert_eq!(receiver.pitch(1), Some(Semitones::new(62.0)));
//! ```
//!
//! # Which method do you need?
//!
//! **To read messages**, call [`receive`](Receiver::receive) with MIDI 2.0 ones, after
//! [`translate`](Receiver::translate) for MIDI 1.0 ones. Both report [`Event`]s for you to act on.
//!
//! **To ask about a note**, use [`pitch`](Receiver::pitch), or about a channel, use
//! [`channel`](Receiver::channel) and [`channel_notes`](Receiver::channel_notes).
//!
//! **To tell it your sound has stopped**, call [`end`](Receiver::end).
//!
//! **To jump in a recording**, take a [`checkpoint`](Receiver::checkpoint) and
//! [`restore`](Receiver::restore) it.
//!
//! # Ids, threads and time
//!
//! You choose each note's id, unique among the notes the receiver keeps. The receiver owns no
//! voice, starts no thread, takes no time and never waits.
//!
//! # What it keeps
//!
//! Each fact is kept in one of three places, so a message is read once:
//!
//! - [`channel_notes`](Receiver::channel_notes): the keys that are down, the pedals, the
//!   all-off messages, Mono and Poly (one note at a time, or many), Omni (all channels read as
//!   one), the Legato Footswitch, Portamento On/Off and Portamento Control. It stores each
//!   note's [`NoteData`], so a note and its release carry the 16-bit velocity and attribute.
//! - A [`ControllerState`] for each channel ([`channel`](Receiver::channel)): the value of
//!   every Control Change, Channel Pressure, Pitch Bend and the Registered Controllers.
//! - A [`PerNoteState`] keyed by the same ids: the per-note controllers, Per-Note Pitch Bend,
//!   Poly Pressure and Per-Note Management.
//!
//! # What a message does
//!
//! - **Note On** starts a note at any velocity. Velocity 0 is a Note On too (section 7.4.2).
//!   **Note Off** releases it with its release velocity (section 7.4.1).
//! - **Control Change** (a knob, slider or pedal) reaches the note rules with its top 7 bits, and
//!   the channel's settings with all 32 (section 7.4.6). The source note of a Portamento Control
//!   (a glide) and the channel count of Mono Mode On are those top 7 bits (section 7.4.6.1).
//!   Control Change 88 is no velocity prefix (section 7.4.6), and 0, 6, 32, 38 and 98 to 101
//!   change nothing.
//! - **Channel Pressure** (pressing harder on keys that are down) and **Pitch Bend** (the pitch
//!   wheel) apply to the whole channel, at 32 bits (sections 7.4.10 and 7.4.11).
//! - **Registered Controllers** (numbered settings) 0 to 5, and Relative ones, set the channel's
//!   settings (sections 7.4.7 and 7.4.8) and stay until set again (MIDI 1.0 Detailed
//!   Specification 4.2.1). RPN 00/03 and 00/04 keep the chosen tuning program and bank. What they
//!   select is the MIDI Tuning Standard's, which is not here. RPN 00/07 is how far one note's
//!   bend reaches (section 7.4.13).
//! - **Assignable Controllers** of bank 120, and Relative ones, are SoundFont's NRPN messages and
//!   are kept as the channel's ([`soundfont_nrpn`]). Others change nothing.
//! - **Per-note messages** reach the notes with their number ([`per_note`](crate::per_note)):
//!   Poly Pressure (section 7.4.3), the per-note controllers and Per-Note Management (section
//!   7.4.5). A per-note controller number the specification reserves moves no note (section 7.4.4).
//! - **Reset All Controllers** (RP-015; Appendix B.2) lifts the pedals, returns the channel's
//!   settings and sets each stored Poly Pressure to 0. It leaves the other per-note values.
//!
//! # Notes that are still fading
//!
//! A *Retarget* or *Retrigger* event moves a sound from one note to another. The note it moved
//! from keeps following its number's per-note values, as a fading tail does, until you call
//! [`end`](Receiver::end) or a Detach arrives (section 7.4.5). Call `end` when nothing of it
//! sounds.
//!
//! # Pitch
//!
//! A sounding note's [`pitch`](Receiver::pitch) is its own pitch plus its channel's
//! ([`channel_pitch`](Receiver::channel_pitch)).
//!
//! The channel's part is the Pitch Bend over its sensitivity, the Channel Tuning, the Master
//! Tuning and the Pitch Control.
//!
//! The note's own part is the first of these that exists, offset by the Per-Note Pitch Bend
//! (section 7.4.15):
//!
//! 1. the Attribute Pitch 7.9 of its Note On;
//! 2. the Pitch 7.25 its number was told;
//! 3. its key, moved by its tuning.
//!
//! An [`Event::PerNote`] says when a note's own pitch moves, and an [`Event::ChannelPitch`] when
//! its channel's does.
//!
//! # Building on it
//!
//! - **Tuning** (the MIDI Tuning Standard, Scale/Octave Tuning):
//!   [`receive_tuned`](Receiver::receive_tuned) takes how far each key sounds from equal
//!   temperament, asked when a note starts, and [`retune`](Receiver::retune) moves a sounding one.
//!   The tuning program and bank are in the channel's [`ControllerState`].
//! - **Master Tuning** (CA-025) belongs to a device and arrives in no channel message. Whatever
//!   keeps the Master settings passes it to
//!   [`set_master_tuning`](Receiver::set_master_tuning).
//! - **A channel that ignores a message** (a General MIDI Rhythm Channel): do not pass it here,
//!   and report a Note Off with
//!   [`receive_ignored_note_off`](Receiver::receive_ignored_note_off). For a note that takes no
//!   Note Off, call [`release`](Receiver::release), then [`end`](Receiver::end) when its sound is
//!   over. A System On is [`reset`](Receiver::reset).
//! - **MPE** (MIDI Polyphonic Expression): start and end a zone's notes here for their pedals and
//!   releases, and take their pitch, pressure and timbre from the MPE receiver.
//!
//! # Memory
//!
//! [`Receiver::new`] sizes it, and nothing allocates after that. It keeps
//! [`Config::channel_notes`]'s count of notes. The per-note state, a few hundred KiB, keeps
//! [`LIVE_NOTES`](crate::per_note::LIVE_NOTES) of each note number: an older one stops following
//! its number's controllers, and [`pitch`](Receiver::pitch) is `None` for it.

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
/// See the [module's quick start](crate::receiver#quick-start), which builds one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// The note rules: how many notes to keep, Basic Channels, mono and pedals.
    pub channel_notes: midi1::Config,
    /// What each channel's knobs and sliders start at.
    pub initial_values: InitialValues,
    /// How far a full per-note pitch bend reaches until RPN 00/07 says otherwise. Section 7.4.13
    /// gives no default.
    pub per_note_bend_range: Semitones,
}

impl Config {
    /// Creates the configuration from those three values.
    ///
    /// See the example on [module's quick start](crate::receiver#quick-start).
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

    /// Returns the most events one call of a [`Receiver`] can report, to size a buffer you copy
    /// them into.
    ///
    /// It is the note rules'
    /// ([`midi1::receiver::Config::max_events`](crate::midi1::receiver::Config::max_events)), one
    /// channel pitch and the per-note state's ([`MAX_EVENTS`]).
    #[must_use]
    pub const fn max_events(&self) -> usize {
        self.channel_notes.max_events() + 1 + MAX_EVENTS
    }
}

/// What you should do, as a [`Receiver`] reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// Start, move, release or stop a note.
    Note(midi1::Event<Id, NoteData>),
    /// A value of one note changed: a [`NoteEvent::Control`] or a [`NoteEvent::Reset`].
    ///
    /// A [`NoteControl::Pitch`](crate::per_note::NoteControl::Pitch) is the note's own pitch,
    /// without its channel's. The values a note starts with follow its start.
    PerNote(NoteEvent<Id>),
    /// Every note of a channel now sounds this far from its own pitch.
    ChannelPitch {
        /// The channel.
        channel: MidiChannel,
        /// The Pitch Bend over its sensitivity, the Channel Tuning, the Master Tuning and the Pitch
        /// Control.
        pitch: Semitones,
    },
}

/// What one message did, returned by [`Receiver::receive`].
#[derive(Debug, PartialEq)]
pub struct Received<'a, Id> {
    /// The note a Note On started or a Note Off ended, or `None` if the message was for no note.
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

/// A snapshot of everything a [`Receiver`] has been told apart from its notes, from
/// [`Receiver::checkpoint`].
///
/// It has each channel's [`ControllerState`], pedals, switches, mode and per-note bend range, the
/// Master Tuning, the Pitch Control, and where the MIDI 1.0 input stands ([`ParserState`]). No
/// note's own value is in it. Its size is fixed.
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
/// `Id` is your own type for naming a note. See the [module page](crate::receiver) for what each
/// message does.
///
/// # Examples
///
/// A key down, then up:
///
/// ```
/// # use core::num::NonZeroUsize;
/// # use tutti_ump::Group;
/// # use tutti_ump::controller_state::InitialValues;
/// # use tutti_ump::midi1::channel_voice::NoteNumber;
/// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
/// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
/// # use tutti_ump::receiver::{Config, Receiver};
/// # use tutti_units::{Cents, Semitones};
/// # let config = Config::new(
/// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
/// #     InitialValues {
/// #         volume: U7::new(100).unwrap(),
/// #         pan: U7::new(64).unwrap(),
/// #         expression: U7::MAX,
/// #         reverb_send: U7::new(40).unwrap(),
/// #         chorus_send: U7::MIN,
/// #         bend_range: Semitones::new(2.0),
/// #         modulation_range: Cents::new(50.0),
/// #     },
/// #     Semitones::new(48.0),
/// # );
/// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
/// # let channel = MidiChannel::MIN;
/// # let key = NoteNumber::new(60).unwrap();
/// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
/// let started = receiver.receive(channel, on, 1, |_| None).note;
/// assert_eq!(started, Some(1));
/// let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
/// let ended = receiver.receive(channel, off, 2, |_| None).note;
/// assert_eq!(ended, Some(1));
/// ```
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
    /// The most messages [`chase`](Self::chase) writes.
    ///
    /// For each channel that is the [`ControllerState`]'s, which count the pedals and switches,
    /// plus two Mode messages, a Portamento Control and the per-note bend range.
    pub const CHASE_MESSAGES: usize = 16 * (ControllerState::CHASE_MESSAGES + 4);

    /// Creates a receiver for the channels of `group`.
    ///
    /// This is the only call that allocates. See the [type's example](Self#examples).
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

    /// Returns the configuration it was built with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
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
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_ump::receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     InitialValues {
    /// #         volume: U7::new(100).unwrap(),
    /// #         pan: U7::new(64).unwrap(),
    /// #         expression: U7::MAX,
    /// #         reverb_send: U7::new(40).unwrap(),
    /// #         chorus_send: U7::MIN,
    /// #         bend_range: Semitones::new(2.0),
    /// #         modulation_range: Cents::new(50.0),
    /// #     },
    /// #     Semitones::new(48.0),
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// use tutti_ump::midi1::channel_voice::Message;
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

    /// Reads one message of `channel`, naming a note it starts `id`.
    ///
    /// On a Mono channel (one note at a time) with other keys still down, a Note Off asks `choose`
    /// which key sounds next, as in
    /// [`midi1::receiver::Receiver::note_off`](crate::midi1::receiver::Receiver::note_off). Keys
    /// are in equal temperament; for another tuning use [`receive_tuned`](Self::receive_tuned).
    ///
    /// See the [type's example](Self#examples).
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Received<'_, Id> {
        self.receive_tuned(channel, message, id, |_, _| Semitones::new(0.0), choose)
    }

    /// Like [`receive`](Self::receive), for keys tuned away from equal temperament.
    ///
    /// `tuning` says how far `key` of `channel` sounds from equal temperament. It is asked when a
    /// note starts.
    ///
    /// # Examples
    ///
    /// Every key a quarter tone sharp:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_ump::receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     InitialValues {
    /// #         volume: U7::new(100).unwrap(),
    /// #         pan: U7::new(64).unwrap(),
    /// #         expression: U7::MAX,
    /// #         reverb_send: U7::new(40).unwrap(),
    /// #         chorus_send: U7::MIN,
    /// #         bend_range: Semitones::new(2.0),
    /// #         modulation_range: Cents::new(50.0),
    /// #     },
    /// #     Semitones::new(48.0),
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

    /// Puts one knob, slider or pedal of `channel` back to what `initial_values` start it at.
    ///
    /// A pedal or switch is lifted, releasing the notes it alone kept down
    /// ([`ControllerState::reset_controller`](crate::controller_state::ControllerState::reset_controller)).
    /// It is for layers that return one setting to its default, as General MIDI 2 does. Portamento
    /// Control (a note to glide from) and the Channel Mode messages have no default and change
    /// nothing.
    ///
    /// # Examples
    ///
    /// Lifting the sustain pedal releases the note it kept sounding:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
    /// receiver.receive(channel, pedal_down, 2, |_| None);
    /// receiver.receive(channel, off, 3, |_| None);
    /// let events = receiver.reset_controller(
    ///     channel,
    ///     ControllerNumber::DAMPER_PEDAL,
    ///     start,
    ///     |_, _| Semitones::new(0.0),
    /// );
    /// assert!(matches!(events[0], Event::Note(midi1::Event::Release { id: 1, .. })));
    /// ```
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
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
    pub fn retune(&mut self, id: Id, tuning: Semitones) -> &[Event<Id>] {
        self.output.out.clear();
        if let Some((address, number)) = self.locate(id) {
            self.output
                .per_note(|state| state.retune(address, number, id, tuning));
        }
        &self.output.out
    }

    /// Sets the device-wide tuning, as an offset from A440, for the notes of `channels`.
    ///
    /// The offset is CA-025's sum of Master Fine and Coarse Tuning. Leave out the channel of a
    /// key-based instrument such as drums, whose keys are not pitches: CA-025 asks that the message
    /// not shift notes there. Returns an [`Event::ChannelPitch`] for each channel of `channels`,
    /// and for each one that a tuning no longer moves.
    ///
    /// # Examples
    ///
    /// A semitone up on every channel:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_ump::receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     InitialValues {
    /// #         volume: U7::new(100).unwrap(),
    /// #         pan: U7::new(64).unwrap(),
    /// #         expression: U7::MAX,
    /// #         reverb_send: U7::new(40).unwrap(),
    /// #         chorus_send: U7::MIN,
    /// #         bend_range: Semitones::new(2.0),
    /// #         modulation_range: Cents::new(50.0),
    /// #     },
    /// #     Semitones::new(48.0),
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
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_ump::receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     InitialValues {
    /// #         volume: U7::new(100).unwrap(),
    /// #         pan: U7::new(64).unwrap(),
    /// #         expression: U7::MAX,
    /// #         reverb_send: U7::new(40).unwrap(),
    /// #         chorus_send: U7::MIN,
    /// #         bend_range: Semitones::new(2.0),
    /// #         modulation_range: Cents::new(50.0),
    /// #     },
    /// #     Semitones::new(48.0),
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
    pub fn set_pitch_control(&mut self, channel: MidiChannel, pitch: Semitones) -> &[Event<Id>] {
        self.output.out.clear();
        self.pitch_control[channel.index()] = pitch;
        self.channel_pitch_moved(channel);
        &self.output.out
    }

    /// Returns what [`set_pitch_control`](Self::set_pitch_control) last gave `channel`, 0 until
    /// then.
    ///
    /// See the example on [`set_pitch_control`](Self::set_pitch_control).
    #[must_use]
    pub fn pitch_control(&self, channel: MidiChannel) -> Semitones {
        self.pitch_control[channel.index()]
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
    /// ([`midi1::receiver::Receiver::release`](crate::midi1::receiver::Receiver::release)). It
    /// still sounds until you call [`end`](Self::end).
    ///
    /// # Examples
    ///
    /// A note that takes no Note Off:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_ump::receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     InitialValues {
    /// #         volume: U7::new(100).unwrap(),
    /// #         pan: U7::new(64).unwrap(),
    /// #         expression: U7::MAX,
    /// #         reverb_send: U7::new(40).unwrap(),
    /// #         chorus_send: U7::MIN,
    /// #         bend_range: Semitones::new(2.0),
    /// #         modulation_range: Cents::new(50.0),
    /// #     },
    /// #     Semitones::new(48.0),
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
            self.output.per_note.release(address, id);
        }
    }

    /// Marks note `id` as fading out by a rule of your own.
    ///
    /// The note rules then treat it as silent, as after [`end`](Self::end): no later note takes it
    /// over and no glide moves it. It still follows its number's per-note values until `end`
    /// (M2-104 section 7.4.5), and All Sound Off still stops it.
    ///
    /// You must call `end` when the sound ends. A note never ended is counted in
    /// [`losses`](Self::losses) when it is forgotten to make room. A key that is still down stays
    /// down: call [`release`](Self::release) first so that no pedal keeps it.
    ///
    /// # Examples
    ///
    /// A fading note keeps its pitch until you end it:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
    /// receiver.fade(1);
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(60.0)));
    /// receiver.end(1);
    /// assert_eq!(receiver.pitch(1), None);
    /// ```
    pub fn fade(&mut self, id: Id) {
        if let Some((address, _)) = self.locate(id) {
            self.output.per_note.release(address, id);
        }
        self.notes.fade(id);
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
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
            self.output.per_note.note_off(Address::from(read), key);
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
    /// ([`midi1::receiver::Receiver::recapture`](crate::midi1::receiver::Receiver::recapture)).
    ///
    /// # Examples
    ///
    /// Pressing the pedal just after the key is let go, then catching the note:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
    /// let events = receiver.recapture(channel);
    /// assert_eq!(events, [Event::Note(midi1::Event::Recapture(1))]);
    /// ```
    pub fn recapture(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.output.out.clear();
        let read = self.notes.voice_channel(channel).unwrap_or(channel);
        let events = self.notes.recapture(channel);
        self.output.notes(read, events, &|_, _| Semitones::new(0.0));
        &self.output.out
    }

    /// Stops any Note Off from ending note `id`
    /// ([`midi1::receiver::Receiver::ignore_note_off`](crate::midi1::receiver::Receiver::ignore_note_off)).
    ///
    /// # Examples
    ///
    /// The Note Off no longer ends the note:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
    /// assert_eq!(receiver.receive(channel, off, 2, |_| None).note, None);
    /// ```
    pub fn ignore_note_off(&mut self, id: Id) {
        self.notes.ignore_note_off(id);
    }

    /// Puts the Basic Channel of `channel` in Mono (one note at a time) or Poly, without an All
    /// Notes Off
    /// ([`midi1::receiver::Receiver::set_mono`](crate::midi1::receiver::Receiver::set_mono)).
    ///
    /// # Examples
    ///
    /// In Mono, a second key takes over from the first:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
    /// let events = receiver.receive(channel, other, 2, |_| None).events;
    /// assert!(events.iter().any(|event| matches!(
    ///     event,
    ///     Event::Note(midi1::Event::Retrigger { from: 1, .. } | midi1::Event::Retarget { from: 1, .. })
    /// )));
    /// ```
    pub fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        self.notes.set_mono(channel, mono);
    }

    /// Puts the knobs and sliders of `channel` to what a fresh receiver with `initial_values` has,
    /// whatever [`Config::initial_values`] says.
    ///
    /// It is for layers that return a device to some status. Notes, pedals, modes and per-note
    /// values stay. [`chase`](Self::chase) still writes the difference from a fresh receiver of
    /// this configuration.
    ///
    /// # Examples
    ///
    /// Giving a channel a wider pitch wheel range of 12 semitones:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// let wide = InitialValues { bend_range: Semitones::new(12.0), ..start };
    /// receiver.reset_channel(channel, wide);
    /// receiver.receive(channel, bend, 1, |_| None);
    /// assert_eq!(receiver.channel_pitch(channel), Semitones::new(12.0));
    /// ```
    pub fn reset_channel(&mut self, channel: MidiChannel, initial_values: InitialValues) {
        self.channels[channel.index()] = ControllerState::new(initial_values);
    }

    /// Resets the settings of `channel` as Reset All Controllers does (RP-015), but leaves the
    /// pedals and switches.
    ///
    /// Each stored Poly Pressure becomes 0, and the pedals and switches keep their values and the
    /// notes go on. It suits a channel whose pedals another channel controls, as in an MPE zone.
    ///
    /// # Examples
    ///
    /// The pitch wheel goes back to rest, and the pedal stays down:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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

    /// Stops every note of `channel` and returns everything it was told to what [`new`](Self::new)
    /// gave.
    ///
    /// That is its pedals, mode, settings and per-note values, with the notes handled as
    /// [`midi1::receiver::Receiver::clear_channel`](crate::midi1::receiver::Receiver::clear_channel)
    /// does. Each sounding note is a [`Stop`](crate::midi1::receiver::Event::Stop) event, and the
    /// channel's pitch follows. The Master Tuning, which is the device's, stays.
    ///
    /// # Examples
    ///
    /// Every sounding note is stopped:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
    /// let events = receiver.clear_channel(channel);
    /// assert_eq!(events[0], Event::Note(midi1::Event::Stop(1)));
    /// ```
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

    /// Gives `to` the settings and pedals of `from`, but not its notes.
    ///
    /// That is its [`ControllerState`] (the tuning selection and SoundFont's NRPN values among it),
    /// and each pedal and switch (CC 64 to 69) down or up as `from` has it. A lifted one releases
    /// what it alone kept down on `to`, and a Sostenuto pedal pressed here catches the keys down on
    /// `to`. It is for a layer that makes `to` one instrument with `from`, as an MPE zone does a
    /// channel that enters it. `tuning` is as in [`receive_tuned`](Self::receive_tuned).
    ///
    /// Not copied: the notes, the modes, the note a Portamento Control named, the per-note values
    /// and per-note bend range (RPN 00/07), the Master Tuning and the Pitch Control. With Omni on
    /// (the receiver listens to every channel as one), both are read as one channel and nothing
    /// changes.
    ///
    /// # Examples
    ///
    /// The second channel takes the pitch wheel of the first:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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

    /// Returns the registered parameter that the MIDI 1.0 input of `channel` has selected.
    ///
    /// It is for a layer that keeps a parameter's value itself, and so works out a Data Increment
    /// or Decrement of it before [`translate`](Self::translate) would.
    ///
    /// # Examples
    ///
    /// Two Control Changes select registered parameter 0, the pitch wheel range:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// use tutti_ump::midi1::channel_voice::Message;
    ///
    /// for controller in [101, 100] {
    ///     let select = Message::ControlChange {
    ///         controller: ControllerNumber::new(controller).unwrap(),
    ///         value: U7::MIN,
    ///     };
    ///     receiver.translate(channel, select);
    /// }
    /// let rpn = receiver.selected_registered(channel);
    /// assert_eq!(rpn, Some(tutti_ump::midi1::parameter_number::Rpn::PITCH_BEND_SENSITIVITY));
    /// ```
    #[must_use]
    pub fn selected_registered(&self, channel: MidiChannel) -> Option<Rpn> {
        self.translator.selected_registered(Address {
            group: self.group,
            channel,
        })
    }

    /// Turns off every voice of every channel, as
    /// [`midi1::receiver::Receiver::turn_voices_off`](crate::midi1::receiver::Receiver::turn_voices_off)
    /// does for one.
    ///
    /// Call it when a port's Active Sensing (a heartbeat message) stops.
    pub fn turn_voices_off(&mut self) -> &[Event<Id>] {
        self.output.out.clear();
        for channel in MidiChannel::all() {
            let events = self.notes.turn_voices_off(channel);
            self.output
                .notes(channel, events, &|_, _| Semitones::new(0.0));
        }
        &self.output.out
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
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
    /// # );
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// # let off = ChannelVoice::note_off(key, Velocity::new(0x4000));
    /// # let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// # let pedal_down =
    /// #     ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// use tutti_ump::midi1::channel_voice::Message;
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

    /// Stops every note and puts the receiver back as it was when `checkpoint` was taken.
    ///
    /// Use it when playback jumps to another place. The checkpoint must come from a receiver built
    /// with the same [`Config`].
    ///
    /// Each sounding note, and each sound still fading, is a
    /// [`Stop`](crate::midi1::receiver::Event::Stop) event, and every per-note value goes with its
    /// note. No other event says what moved, so read each channel's pitch and settings again.
    /// [`losses`](Self::losses) stay. It does not allocate.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_ump::receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     InitialValues {
    /// #         volume: U7::new(100).unwrap(),
    /// #         pan: U7::new(64).unwrap(),
    /// #         expression: U7::MAX,
    /// #         reverb_send: U7::new(40).unwrap(),
    /// #         chorus_send: U7::MIN,
    /// #         bend_range: Semitones::new(2.0),
    /// #         modulation_range: Cents::new(50.0),
    /// #     },
    /// #     Semitones::new(48.0),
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
    /// receiver.restore(&before);
    /// assert_eq!(receiver.pitch(1), None);
    /// assert_eq!(receiver.channel_pitch(channel), Semitones::new(0.0));
    /// ```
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

    /// Forgets every note, key and pedal position, and keeps the modes, switches, channel settings
    /// and per-note values.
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
    /// After the pitch wheel moves, the channel remembers it:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
    pub fn channel(&self, channel: MidiChannel) -> &ControllerState {
        &self.channels[channel.index()]
    }

    /// Returns how far the notes of `channel` sound from their own pitches.
    ///
    /// It is the Pitch Bend over its sensitivity, the Channel Tuning, the
    /// [Master Tuning](Self::master_tuning) and the [Pitch Control](Self::pitch_control).
    ///
    /// See the example on [`restore`](Self::restore).
    #[must_use]
    pub fn channel_pitch(&self, channel: MidiChannel) -> Semitones {
        let index = channel.index();
        self.channels[index].pitch() + self.pitch_control[index] + self.master_tuning(channel)
    }

    /// Returns the pitch note `id` sounds at, as a note number, or `None` if the note has ended or
    /// its number no longer keeps it.
    ///
    /// It is the note's own pitch plus its channel's (see [Pitch](crate::receiver#pitch)).
    ///
    /// # Examples
    ///
    /// A per-note bend moves one note, here all the way up by its range of 48 semitones:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::control_change::ControllerNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};
    /// # use tutti_ump::receiver::{Config, Event, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let start = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     start,
    /// #     Semitones::new(48.0),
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
    /// assert_eq!(receiver.key_pitch(1), Some(Semitones::new(60.0)));
    /// assert_eq!(receiver.per_note_bend(1), Some(Semitones::new(48.0)));
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(108.0)));
    /// ```
    #[must_use]
    pub fn pitch(&self, id: Id) -> Option<Semitones> {
        let (address, number) = self.locate(id)?;
        let own = self.output.per_note.pitch(address, number, id)?;
        Some(own.to_semitones() + self.channel_pitch(address.channel))
    }

    /// Returns the pitch of note `id`'s key, without bend or anything of its channel's, or `None`
    /// as [`pitch`](Self::pitch) does.
    ///
    /// It is the pitch the note was told (Registered Per-Note Controller #3, Pitch 7.25, or
    /// Attribute Pitch 7.9), else its note number moved by the tuning it was given
    /// ([`receive_tuned`](Self::receive_tuned)). A note's own pitch stands for key and tuning both,
    /// as M2-104 sections 7.4.15.2 and 7.4.15.3 have it override the MIDI Tuning Standard. A tuning
    /// that changes afterwards does not take it back.
    ///
    /// See the example on [`pitch`](Self::pitch).
    #[must_use]
    pub fn key_pitch(&self, id: Id) -> Option<Semitones> {
        let (address, number) = self.locate(id)?;
        self.output.per_note.key_pitch(address, number, id)
    }

    /// Returns how far the per-note pitch bend of note `id` moves it, or `None` as
    /// [`pitch`](Self::pitch) does.
    ///
    /// It is over its channel's per-note bend range (RPN 00/07), and 0 for a note never bent. A
    /// note sounds at its [`key_pitch`](Self::key_pitch), plus this, plus its
    /// [`channel_pitch`](Self::channel_pitch).
    ///
    /// See the example on [`pitch`](Self::pitch).
    #[must_use]
    pub fn per_note_bend(&self, id: Id) -> Option<Semitones> {
        let (address, number) = self.locate(id)?;
        self.output.per_note.per_note_bend(address, number, id)
    }

    /// Writes the messages that tell a fresh receiver of the same configuration what the channels
    /// have been told.
    ///
    /// Use it to bring a new listener up to date. It writes:
    ///
    /// - a Mode message for a mode that changed;
    /// - each [`ControllerState`]'s messages ([`ControllerState::chase`]);
    /// - a per-note bend range (RPN 00/07) that differs from the configured one;
    /// - a waiting Portamento Control.
    ///
    /// A pedal or switch (CC 64 to 69) is written as the position the note rules have it in, with
    /// the value the channel was told where that says the same. There are at most
    /// [`CHASE_MESSAGES`](Self::CHASE_MESSAGES).
    ///
    /// Not carried: the notes, the keys Sostenuto caught, the controllers that are events, the
    /// per-note values, the key a portamento glides from, and the Master Tuning and Pitch Control,
    /// which are no channel messages.
    ///
    /// # Examples
    ///
    /// A second receiver catches up with the pitch wheel:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
    /// # use tutti_ump::receiver::{Config, Receiver};
    /// # use tutti_units::{Cents, Semitones};
    /// # let config = Config::new(
    /// #     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    /// #     InitialValues {
    /// #         volume: U7::new(100).unwrap(),
    /// #         pan: U7::new(64).unwrap(),
    /// #         expression: U7::MAX,
    /// #         reverb_send: U7::new(40).unwrap(),
    /// #         chorus_send: U7::MIN,
    /// #         bend_range: Semitones::new(2.0),
    /// #         modulation_range: Cents::new(50.0),
    /// #     },
    /// #     Semitones::new(48.0),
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

    /// Like [`chase`](Self::chase), for a receiver whose channels do not start as
    /// [`new`](Self::new) leaves them.
    ///
    /// There each [`ControllerState`] has `initial_values`, and the Basic Channels in `mono` are in
    /// Mono, the others in Poly. Omni is as configured. It is for a layer that puts a device in a
    /// status of its own with [`reset_channel`](Self::reset_channel) and
    /// [`set_mono`](Self::set_mono).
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

    /// Returns how much was lost: what was [evicted](Losses::evicted) from a full set of notes or
    /// per-note table, and the Data Entry messages of MIDI 1.0 input that were dropped.
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut losses = self.notes.losses();
        losses += self.output.per_note.losses();
        losses += self.translator.losses();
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
