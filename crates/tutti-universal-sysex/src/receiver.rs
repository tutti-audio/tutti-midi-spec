//! Plays notes at the right pitch when tuning messages arrive: the MIDI Tuning Standard (MIDI
//! Tuning Updated Specification with CA-020, CA-021 and RP-020) and the Master Tuning (CA-025).
//!
//! [`Receiver`] sits on top of [`tutti_ump::receiver::Receiver`]
//! ([`channel_voice_receiver`](Receiver::channel_voice_receiver)), which decides which notes sound.
//! This one adds what Universal System Exclusive says about their pitch. It keeps:
//!
//! - the tuning programs and each channel's Scale/Octave offsets, in a [`tuning::Store`](Store);
//! - the Master Volume, Balance and Tuning, in a [`Master`];
//! - the tuning of each sounding note.
//!
//! Give it a Group's Channel Voice messages with [`receive`](Receiver::receive) (MIDI 1.0 ones
//! through [`translate`](Receiver::translate)). Give it the Universal messages from a
//! [`universal::Reader`] with [`receive_universal`](Receiver::receive_universal). It owns no
//! synthesizer voice, starts no thread and never waits.
//!
//! # Examples
//!
//! See [`Receiver`].
//!
//! # A note's pitch
//!
//! A note's *key tuning* ([`note_tuning`](Receiver::note_tuning)) is how far its key sounds from
//! equal temperament, the normal tuning. It is the offset in the channel's selected tuning program,
//! plus the channel's Scale/Octave offset for the key's note name. A Note On takes it as stored
//! then, and [`pitch`](channel_voice::Receiver::pitch) includes it.
//!
//! The *Master Tuning* is separate: it is part of the channel's pitch
//! ([`channel_pitch`](channel_voice::Receiver::channel_pitch)), beside Pitch Bend and Channel
//! Tuning, with which CA-025 sums it.
//!
//! # What moves a sounding note
//!
//! A sounding note, fading or not, moves without a new attack, and an [`Event::Retune`] tells you,
//! when:
//!
//! - a real-time **Single Note Tuning Change** names its key in the program its channel plays
//!   (MIDI Tuning Updated Specification p.2). A "no change" word (`7F 7F 7F`) names no key.
//! - a **Tuning Program or Bank Select** (RPN 00/03, 00/04) arrives on its channel (p.3). A bank or
//!   program there is no room for is ignored, the channel keeps its selection, and it is counted.
//! - a real-time **Scale/Octave Tuning** names its channel (p.6).
//!
//! Each moves only its own part. A **non-real-time** change and a dump are stored and move nothing
//! (p.5: such a change does not update the sounding notes), and no later real-time message brings
//! them to a sounding note on the side.
//!
//! On a Mono Channel, returning to a key is the same note, so the fading tail and the new attack
//! share one id and one key tuning. If they started at different tunings, the next real-time
//! message that names the note reports [`Event::Retune`] even if the new attack's tuning is
//! unchanged. Apply it to every sound of the id to bring the tail along.
//!
//! # Dump requests
//!
//! A *Bulk Tuning Dump Request* asks the device to send a tuning back. When one for this device
//! ([`Config::device`]) or all devices arrives (MIDI Tuning Updated Specification p.2),
//! [`receive_universal`](Receiver::receive_universal) puts the answer in [`Response::reply`], which
//! you send ([`Addressed::payload`]).
//!
//! The request with a bank byte gets a Key-Based Tuning Dump, its bank form (p.4). The dump carries
//! this device's ID, the program's name and its 128 pitches, with the XOR checksum (p.6). A "no
//! change" word you stored is sent as equal temperament, the pitch the key plays (p.2). No
//! Scale/Octave offset or Master Tuning is in it, since the request names no channel.
//!
//! A program with nothing stored is answered too, with equal temperament and a blank name. A bank
//! or program there is no room for is ignored (p.3) and counted.
//!
//! # Channels that take no tuning
//!
//! On a drum channel each key is a different sound, not a pitch, so CA-025 asks that the Master
//! Tuning not shift them. [`set_tuned_channels`](Receiver::set_tuned_channels) names the channels
//! whose keys are pitches; the others take no key tuning and no Master Tuning. Which channels those
//! are is the instrument's to say (General MIDI 2 calls them Rhythm Channels). Every channel is
//! tuned until you say otherwise.
//!
//! # System On
//!
//! [`reset`](Receiver::reset) does what General MIDI 2 asks of System On: the initial status (GM2
//! section 4.9.1, p.22). The Master Volume, Balance and Tuning go back to their defaults, whichever
//! ID they were sent to (sections 4.1 to 4.3, p.16). Every channel plays equal temperament (section
//! 2.7.1.1, p.3).
//!
//! Neither GM2 nor the MIDI Tuning Standard says to clear the tuning memory, so stored programs
//! stay. A channel plays equal temperament even if the program it starts on, 0 of bank 0, holds
//! something else. That lasts until the channel selects a tuning (RPN 00/03, 00/04) or that program
//! is stored into again (a dump, a Single Note Tuning Change that names a frequency, or
//! [`set_table`](Receiver::set_table)).
//!
//! # Memory
//!
//! [`Receiver::new`] sets aside all memory, and nothing allocates after that. It keeps the tuning
//! of twice [`midi1::receiver::Config::notes`](tutti_midi1::receiver::Config::notes) notes: every
//! note the note receiver keeps, and as many that moved away or are fading and have not been
//! [ended](Receiver::end). Past that, the oldest of those no longer follows a tuning message.

use alloc::vec::Vec;

use tutti_midi_set::Set;
use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{DataEntry, Rpn};
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::Group;
use tutti_ump::controller_state::InitialValues;
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::receiver::{self as channel_voice, NoteData, ParserState};
use tutti_units::{Losses, Semitones};

use crate::device_control::{self, master::Master};
use crate::tuning::{
    Capacity, Changed, KeyChanges, KeyTable, Name, NoSuchTuning, NonRealTime, RealTime, Store,
};
use crate::{Addressed, DeviceId, Recipient, Universal, universal};

/// What a [`Receiver`] is built with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// Settings of the underlying receiver of Channel Voice messages.
    pub channel_voice: channel_voice::Config,
    /// How many tuning banks, and programs in each, to make room for.
    pub tuning: Capacity,
    /// This device's ID, sent in its replies.
    pub device: DeviceId,
}

impl Config {
    /// Creates a configuration for the device [`DeviceId::DEFAULT`].
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::{U7, receiver as midi1};
    /// use tutti_ump::controller_state::InitialValues;
    /// use tutti_ump::receiver as channel_voice;
    /// use tutti_units::{Cents, Semitones};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::receiver::Config;
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// // The controller values a channel starts with, here those of General MIDI.
    /// let initial = InitialValues {
    ///     volume: U7::new(100).unwrap(),
    ///     pan: U7::new(64).unwrap(),
    ///     expression: U7::MAX,
    ///     reverb_send: U7::new(40).unwrap(),
    ///     chorus_send: U7::MIN,
    ///     bend_range: Semitones::new(2.0),
    ///     modulation_range: Cents::new(50.0),
    /// };
    /// let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// let channel = channel_voice::Config::new(notes, initial, Semitones::new(48.0));
    /// let config = Config::new(channel, Capacity::DEFAULT).with_device(DeviceId::new(5).unwrap());
    /// assert_eq!(config.device.get(), 5);
    /// ```
    #[must_use]
    pub const fn new(channel_voice: channel_voice::Config, tuning: Capacity) -> Self {
        Self {
            channel_voice,
            tuning,
            device: DeviceId::DEFAULT,
        }
    }

    /// Returns the configuration for device `device`, the ID its [`universal::Reader`] reads for.
    ///
    /// See the example of [`new`](Self::new).
    #[must_use]
    pub const fn with_device(mut self, device: DeviceId) -> Self {
        self.device = device;
        self
    }

    /// Returns the most events one call of the receiver reports, to size your own buffer.
    ///
    /// That is the channel voice receiver's
    /// ([`channel_voice::Config::max_events`](tutti_ump::receiver::Config::max_events)) plus, for
    /// every note whose tuning is kept, a retune and a per-note pitch.
    #[must_use]
    pub const fn max_events(&self) -> usize {
        self.channel_voice.max_events()
            + 2 * sounding_capacity(self.channel_voice.channel_notes.notes.get())
    }
}

/// Something you should do after a message.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// An event of the underlying note receiver.
    ChannelVoice(channel_voice::Event<Id>),
    /// The sounding note `id` is now `tuning` from equal temperament: move it with no new
    /// attack. A note with a bent Per-Note Pitch is also told that pitch by the
    /// [`Event::ChannelVoice`] that follows.
    Retune {
        /// The note.
        id: Id,
        /// Its key tuning.
        tuning: Semitones,
    },
}

/// What a Channel Voice message did.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Received<'a, Id> {
    /// The note a Note On started or a Note Off ended, or `None` for another message.
    pub note: Option<Id>,
    /// What to do, in order.
    pub events: &'a [Event<Id>],
}

/// What a Universal message did.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Response<'a, Id> {
    /// What to do, in order.
    pub events: &'a [Event<Id>],
    /// A message to send back, or `None` when none is asked for.
    pub reply: Option<Addressed>,
}

/// How far a key sounds from equal temperament, in the parts the tuning messages move apart.
#[derive(Clone, Copy, Debug)]
struct KeyTuning {
    /// The selected tuning program's offset.
    program: Semitones,
    /// The channel's Scale/Octave offset.
    scale_octave: Semitones,
}

impl KeyTuning {
    const EQUAL_TEMPERAMENT: Self = Self {
        program: Semitones::new(0.0),
        scale_octave: Semitones::new(0.0),
    };

    fn total(self) -> Semitones {
        self.program + self.scale_octave
    }
}

/// A note that has a sound.
#[derive(Clone, Copy, Debug)]
struct Sounding<Id> {
    id: Id,
    channel: MidiChannel,
    key: NoteNumber,
    tuning: KeyTuning,
    /// Whether the note rules see no sound of it: it moved away or is fading.
    moved_away: bool,
    /// Whether an earlier sound of this strike, returned to since, may be at another tuning.
    apart: bool,
}

/// What a key is tuned by: the store, each channel's selection and the channels that take it.
#[derive(Clone, Copy)]
struct Tunings<'a> {
    store: &'a Store,
    selected: [(U7, U7); 16],
    tuned: Set<MidiChannel>,
    /// The channels a reset left in equal temperament, whatever their program holds.
    equal_tempered: Set<MidiChannel>,
}

impl Tunings<'_> {
    fn key_tuning(&self, channel: MidiChannel, key: NoteNumber) -> KeyTuning {
        if !self.tuned.contains(channel) {
            return KeyTuning::EQUAL_TEMPERAMENT;
        }
        let (bank, program) = self.selected[channel.index()];
        let program = if self.equal_tempered.contains(channel) {
            Semitones::new(0.0)
        } else {
            self.store.program_offset(bank, program, key)
        };
        KeyTuning {
            program,
            scale_octave: self.store.scale_octave_offset(channel, key),
        }
    }
}

/// The part of the sounding notes' tuning a message moves.
#[derive(Clone, Copy)]
enum TuningPart {
    Program,
    ScaleOctave,
}

/// A snapshot of everything a [`Receiver`] remembers apart from its notes.
///
/// Take one with [`checkpoint`](Receiver::checkpoint) and go back to it with
/// [`restore`](Receiver::restore), for instance when playback jumps. It holds the tuning programs
/// with their names, the Scale/Octave offsets, the Master settings, the tuned channels and the
/// underlying [`Checkpoint`](channel_voice::Checkpoint). Its size depends on the receiver's
/// [`Capacity`].
#[derive(Clone, Debug)]
pub struct Checkpoint {
    channel_voice: channel_voice::Checkpoint,
    store: Store,
    master: Master,
    tuned: Set<MidiChannel>,
    equal_tempered: Set<MidiChannel>,
}

/// A [`Checkpoint`] from a receiver with a different tuning capacity; nothing was restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the checkpoint holds tunings of another capacity than the receiver's")]
pub struct CapacityMismatch {
    /// The capacity the checkpoint was taken with.
    pub checkpoint: Capacity,
    /// The capacity of this receiver.
    pub receiver: Capacity,
}

/// Keeps the right pitch for every note of one Group as tuning messages arrive.
///
/// `Id` is your name for a note. See [the module docs](self) for what moves a note.
///
/// # Examples
///
/// A note is sounding, and a real-time message retunes its key:
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_midi1::{MidiChannel, U7, receiver as midi1};
/// use tutti_ump::Group;
/// use tutti_ump::controller_state::InitialValues;
/// use tutti_ump::midi2::{ChannelVoice, Velocity};
/// use tutti_ump::receiver as channel_voice;
/// use tutti_units::{Cents, Semitones};
/// use tutti_universal_sysex::receiver::{Config, Receiver};
/// use tutti_universal_sysex::tuning::{Capacity, FrequencyData, KeyChange, KeyChanges, RealTime};
/// use tutti_universal_sysex::{Addressed, Recipient, Universal, universal};
///
/// let channel_config = channel_voice::Config::new(
///     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
///     InitialValues {
///         volume: U7::new(100).unwrap(),
///         pan: U7::new(64).unwrap(),
///         expression: U7::MAX,
///         reverb_send: U7::new(40).unwrap(),
///         chorus_send: U7::MIN,
///         bend_range: Semitones::new(2.0),
///         modulation_range: Cents::new(50.0),
///     },
///     Semitones::new(48.0),
/// );
/// let config = Config::new(channel_config, Capacity::DEFAULT);
/// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
/// let key = NoteNumber::new(60).unwrap();
/// let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
/// receiver.receive(MidiChannel::MIN, on, 1, |_| None);
///
/// // A real-time change of key 60 to note 61's pitch moves the sounding note.
/// let mut changes = KeyChanges::new();
/// let frequency = FrequencyData::equal_tempered(NoteNumber::new(61).unwrap());
/// let _ = changes.push_within_capacity(KeyChange { key, frequency });
/// let change = RealTime::NoteChange { program: U7::MIN, changes };
/// receiver.receive_universal(Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::RealTime(universal::RealTime::MidiTuningStandard(change)),
/// });
/// assert_eq!(receiver.note_tuning(1), Some(Semitones::new(1.0)));
/// assert_eq!(receiver.channel_voice_receiver().pitch(1), Some(Semitones::new(61.0)));
/// ```
#[derive(Debug)]
pub struct Receiver<Id> {
    config: Config,
    channel_voice: channel_voice::Receiver<Id>,
    store: Store,
    master: Master,
    tuned: Set<MidiChannel>,
    /// The channels on program 0 of bank 0 by a [`reset`](Receiver::reset), which has not been
    /// stored into since: they play equal temperament.
    equal_tempered: Set<MidiChannel>,
    /// Oldest first.
    sounding: Vec<Sounding<Id>>,
    out: Vec<Event<Id>>,
}

/// The most notes whose tuning is kept.
const fn sounding_capacity(notes: usize) -> usize {
    notes * 2
}

impl<Id: Copy + Eq> Clone for Receiver<Id> {
    /// The copy has the same room as the original, so it does not allocate later.
    // A derived clone would shrink the vectors, and a message would then allocate.
    fn clone(&self) -> Self {
        let mut sounding = Vec::with_capacity(self.sounding.capacity());
        sounding.extend_from_slice(&self.sounding);
        Self {
            config: self.config,
            channel_voice: self.channel_voice.clone(),
            store: self.store.clone(),
            master: self.master,
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
            sounding,
            out: Vec::with_capacity(self.out.capacity()),
        }
    }
}

impl<Id: Copy + Eq> Receiver<Id> {
    /// The most payload bytes of a reply: a Key-Based Tuning Dump, which names a bank.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::receiver::Receiver;
    ///
    /// // The most SysEx7 packets, six bytes each, to leave room for.
    /// assert_eq!(Receiver::<u8>::MAX_REPLY_LEN.div_ceil(6), 68);
    /// ```
    pub const MAX_REPLY_LEN: usize = 407;

    /// Creates a receiver of `group`'s channels.
    ///
    /// Every program starts in equal temperament, with no Scale/Octave offset, the Master settings
    /// at power-up and every channel tuned. It allocates here and nowhere else. See
    /// [the type's example](Self#examples).
    #[must_use]
    pub fn new(group: Group, config: Config) -> Self {
        let notes = config.channel_voice.channel_notes.notes.get();
        Self {
            config,
            channel_voice: channel_voice::Receiver::new(group, config.channel_voice),
            store: Store::new(config.tuning),
            master: Master::new(),
            tuned: MidiChannel::all().collect(),
            equal_tempered: Set::masked(0),
            sounding: Vec::with_capacity(sounding_capacity(notes)),
            out: Vec::with_capacity(config.max_events()),
        }
    }

    /// Returns what it was built with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
    }

    /// Returns where the MIDI 1.0 input stands
    /// ([`channel_voice::Receiver::parser_state`](tutti_ump::receiver::Receiver::parser_state)).
    #[must_use]
    pub fn parser_state(&self) -> ParserState {
        self.channel_voice.parser_state()
    }

    /// Puts the MIDI 1.0 input back where `state` was read
    /// ([`channel_voice::Receiver::restore_parser_state`](tutti_ump::receiver::Receiver::restore_parser_state)).
    ///
    /// See the example of [`restore`](Self::restore).
    pub fn restore_parser_state(&mut self, state: &ParserState) {
        self.channel_voice.restore_parser_state(state);
    }

    /// Turns a MIDI 1.0 message of `channel` into MIDI 2.0, for [`receive`](Self::receive)
    /// ([`channel_voice::Receiver::translate`](tutti_ump::receiver::Receiver::translate)).
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        self.channel_voice.translate(channel, message)
    }

    /// Reads one Channel Voice message of `channel`, a Note On as the note `id`.
    ///
    /// It does what [`channel_voice::Receiver::receive`](tutti_ump::receiver::Receiver::receive)
    /// does, and tunes: a note that starts takes its key's tuning, and a Tuning Program or Bank
    /// Select (RPN 00/03, 00/04, relative too) retunes the channel's sounding notes. See
    /// [the type's example](Self#examples).
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Received<'_, Id> {
        self.out.clear();
        let read = self.channel_voice.channel_notes().voice_channel(channel);
        let selected = match read {
            Some(read) => match self.apply_selection(read, message) {
                Some(Ok(())) => {
                    self.equal_tempered.remove(read);
                    Some(read)
                }
                // MTS: a number there is no program or bank for is ignored.
                Some(Err(())) => {
                    return Received {
                        note: None,
                        events: &self.out,
                    };
                }
                None => None,
            },
            None => None,
        };
        let tunings = Tunings {
            store: &self.store,
            selected: selections(&self.channel_voice),
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
        };
        let received = self.channel_voice.receive_tuned(
            channel,
            message,
            id,
            |channel, key| tunings.key_tuning(channel, key).total(),
            choose,
        );
        for &event in received.events {
            self.out.push(Event::ChannelVoice(event));
            if let channel_voice::Event::Note(event) = event {
                track(&mut self.sounding, tunings, event);
            }
        }
        let note = received.note;
        if let Some(read) = selected {
            self.retune(TuningPart::Program, |note, _| note == read);
        }
        Received {
            note,
            events: &self.out,
        }
    }

    /// Sets Control Change `controller` on `channel` back to its initial value, and returns what
    /// that does
    /// ([`channel_voice::Receiver::reset_controller`](tutti_ump::receiver::Receiver::reset_controller)).
    ///
    /// A note that a lifted pedal starts again takes its key's tuning.
    pub fn reset_controller(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        initial_values: InitialValues,
    ) -> &[Event<Id>] {
        self.out.clear();
        let tunings = Tunings {
            store: &self.store,
            selected: selections(&self.channel_voice),
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
        };
        let events = self.channel_voice.reset_controller(
            channel,
            controller,
            initial_values,
            |channel, key| tunings.key_tuning(channel, key).total(),
        );
        for &event in events {
            self.out.push(Event::ChannelVoice(event));
            if let channel_voice::Event::Note(event) = event {
                track(&mut self.sounding, tunings, event);
            }
        }
        &self.out
    }

    /// Reads one Universal message for this device, as a [`universal::Reader`] returns it.
    ///
    /// - **Master Fine and Coarse Tuning** (CA-025) move the pitch of every tuned channel, each
    ///   with a [`channel_voice::Event::ChannelPitch`].
    /// - **Master Volume and Balance** (M1 p.57) are kept in [`master`](Self::master), which you
    ///   read when you render; there is no event.
    /// - **MIDI Tuning** does what [the module docs](self) say. A dump request puts the dump in
    ///   [`Response::reply`].
    ///
    /// Every other message changes nothing here. See [the type's example](Self#examples).
    pub fn receive_universal(&mut self, heard: Addressed) -> Response<'_, Id> {
        self.out.clear();
        let mut reply = None;
        match heard.message {
            Universal::RealTime(universal::RealTime::DeviceControl(message)) => {
                self.apply_device_control(heard.device_id, message);
            }
            Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(message)) => {
                // A request is answered; anything else is a setup message, which moves no
                // sounding note.
                match message {
                    NonRealTime::BulkTuningDumpRequest { program } => {
                        reply = self.dump_reply(heard.device_id, None, program);
                    }
                    NonRealTime::BulkTuningDumpRequestBank { bank, program } => {
                        reply = self.dump_reply(heard.device_id, Some(bank), program);
                    }
                    _ => {
                        let changed = self.store.apply_non_real_time(&message);
                        let change = match &message {
                            NonRealTime::SingleNoteTuningChangeWithBank(change) => {
                                Some(&change.changes)
                            }
                            _ => None,
                        };
                        self.end_equal_temperament_after_store(changed, change);
                    }
                }
            }
            Universal::RealTime(universal::RealTime::MidiTuningStandard(message)) => {
                self.apply_real_time_tuning(&message);
            }
            _ => {}
        }
        Response {
            events: &self.out,
            reply,
        }
    }

    /// Sets which channels' keys are pitches; the others take no key tuning and no Master Tuning.
    ///
    /// See [the module docs](self#channels-that-take-no-tuning). A sounding note keeps its key
    /// tuning until a message moves it. A channel whose pitch the Master Tuning now moves, or no
    /// longer does, is reported.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_ump::receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial, Semitones::new(48.0));
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// use tutti_midi_set::Set;
    ///
    /// receiver.set_tuned_channels(Set::from_iter([first]));
    /// assert!(receiver.tuned_channels().contains(first));
    /// assert!(!receiver.tuned_channels().contains(second));
    /// ```
    pub fn set_tuned_channels(&mut self, channels: Set<MidiChannel>) -> &[Event<Id>] {
        self.out.clear();
        self.tuned = channels;
        if self.master.tuning() != Semitones::new(0.0) {
            self.master_tuning_moved();
        }
        &self.out
    }

    /// Returns the channels that take key and Master Tuning.
    #[must_use]
    pub fn tuned_channels(&self) -> Set<MidiChannel> {
        self.tuned
    }

    /// Ends note `id` by a rule of your own
    /// ([`channel_voice::Receiver::release`](tutti_ump::receiver::Receiver::release)).
    ///
    /// See the example of [`end`](Self::end).
    pub fn release(&mut self, id: Id) {
        self.channel_voice.release(id);
    }

    /// Marks note `id` as fading by a rule of your own
    /// ([`channel_voice::Receiver::fade`](tutti_ump::receiver::Receiver::fade)).
    ///
    /// It still follows tuning messages until [`end`](Self::end).
    ///
    /// See the example of [`end`](Self::end).
    pub fn fade(&mut self, id: Id) {
        self.channel_voice.fade(id);
        for note in &mut self.sounding {
            note.moved_away |= note.id == id;
        }
    }

    /// Tells of a Note Off you do not pass to [`receive`](Self::receive)
    /// ([`channel_voice::Receiver::receive_ignored_note_off`](tutti_ump::receiver::Receiver::receive_ignored_note_off)).
    ///
    /// See the example of [`ignore_note_off`](Self::ignore_note_off).
    pub fn receive_ignored_note_off(&mut self, channel: MidiChannel, key: NoteNumber) {
        self.channel_voice.receive_ignored_note_off(channel, key);
    }

    /// Forgets note `id`, whose sound is over
    /// ([`channel_voice::Receiver::end`](tutti_ump::receiver::Receiver::end)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_ump::receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial, Semitones::new(48.0));
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// receiver.receive(first, ChannelVoice::note_on(key, Velocity::new(0x8000)), 1, |_| None);
    /// // Ended notes are forgotten, so they have no tuning.
    /// assert!(receiver.note_tuning(1).is_some());
    /// receiver.release(1);
    /// receiver.fade(1);
    /// receiver.end(1);
    /// assert_eq!(receiver.note_tuning(1), None);
    /// ```
    pub fn end(&mut self, id: Id) {
        self.channel_voice.end(id);
        self.sounding.retain(|note| note.id != id);
    }

    /// Lets the damper pedal of `channel` catch its releasing notes again
    /// ([`channel_voice::Receiver::recapture`](tutti_ump::receiver::Receiver::recapture)).
    ///
    /// See the example of [`ignore_note_off`](Self::ignore_note_off).
    pub fn recapture(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.out.clear();
        let events = self.channel_voice.recapture(channel);
        self.out
            .extend(events.iter().map(|&event| Event::ChannelVoice(event)));
        &self.out
    }

    /// Makes no Note Off end note `id` from now on
    /// ([`channel_voice::Receiver::ignore_note_off`](tutti_ump::receiver::Receiver::ignore_note_off)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_ump::receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial, Semitones::new(48.0));
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// receiver.receive(first, ChannelVoice::note_on(key, Velocity::new(0x8000)), 1, |_| None);
    /// receiver.ignore_note_off(1);
    /// // The key comes up, but the note keeps sounding.
    /// receiver.receive_ignored_note_off(first, key);
    /// assert!(receiver.note_tuning(1).is_some());
    /// // No damper pedal is down, so there is nothing to catch.
    /// assert!(receiver.recapture(first).is_empty());
    /// ```
    pub fn ignore_note_off(&mut self, id: Id) {
        self.channel_voice.ignore_note_off(id);
    }

    /// Puts `channel` in Mono or Poly mode, with no All Notes Off
    /// ([`channel_voice::Receiver::set_mono`](tutti_ump::receiver::Receiver::set_mono)).
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        self.channel_voice.set_mono(channel, mono);
    }

    /// Puts the controllers of `channel` as a new receiver with `initial_values` has them
    /// ([`channel_voice::Receiver::reset_channel`](tutti_ump::receiver::Receiver::reset_channel)).
    ///
    /// This includes its tuning program and bank. A sounding note keeps its key tuning.
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn reset_channel(&mut self, channel: MidiChannel, initial_values: InitialValues) {
        self.channel_voice.reset_channel(channel, initial_values);
    }

    /// Does what Reset All Controllers does to `channel`, leaving its pedals
    /// ([`channel_voice::Receiver::reset_controllers`](tutti_ump::receiver::Receiver::reset_controllers)).
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn reset_controllers(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.out.clear();
        let events = self.channel_voice.reset_controllers(channel);
        self.out
            .extend(events.iter().map(|&event| Event::ChannelVoice(event)));
        &self.out
    }

    /// Stops every note of `channel`, fading ones too, and resets what the channel was told
    /// ([`channel_voice::Receiver::clear_channel`](tutti_ump::receiver::Receiver::clear_channel)).
    ///
    /// The stored tunings, the channel's Scale/Octave offsets and the Master settings stay.
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn clear_channel(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.out.clear();
        self.sounding.retain(|note| note.channel != channel);
        let events = self.channel_voice.clear_channel(channel);
        self.out
            .extend(events.iter().map(|&event| Event::ChannelVoice(event)));
        &self.out
    }

    /// Copies to channel `to` what channel `from` was told, apart from its notes
    /// ([`channel_voice::Receiver::copy_channel`](tutti_ump::receiver::Receiver::copy_channel)).
    ///
    /// This includes `from`'s tuning program and bank, and whether a [`reset`](Self::reset) left it
    /// in equal temperament. A sounding note of `to` takes its key's tuning from that program. The
    /// Scale/Octave offsets of `to` stay, since the MIDI Tuning Standard names the channels they
    /// are for.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_ump::receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial, Semitones::new(48.0));
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// use tutti_units::Semitones as Pitch;
    /// use tutti_ump::midi2::BendValue;
    /// # let initial_again = initial;
    /// // A full bend is 2 semitones with these initial values.
    /// receiver.receive(first, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// receiver.copy_channel(first, second);
    /// let notes = receiver.channel_voice_receiver();
    /// assert_eq!(notes.channel_pitch(second), notes.channel_pitch(first));
    ///
    /// receiver.set_pitch_control(second, Pitch::new(1.0));
    /// receiver.set_mono(second, true);
    /// receiver.reset_controllers(second);
    /// receiver.reset_channel(second, initial_again);
    /// receiver.clear_channel(second);
    /// // Nothing came as MIDI 1.0, so no registered parameter is selected.
    /// assert_eq!(receiver.selected_registered(first), None);
    /// ```
    pub fn copy_channel(&mut self, from: MidiChannel, to: MidiChannel) -> &[Event<Id>] {
        self.out.clear();
        let notes = self.channel_voice.channel_notes();
        let (Some(source), Some(read)) = (notes.voice_channel(from), notes.voice_channel(to))
        else {
            return &self.out;
        };
        if source == read {
            return &self.out;
        }
        if self.equal_tempered.contains(source) {
            self.equal_tempered.insert(read);
        } else {
            self.equal_tempered.remove(read);
        }
        let mut selected = selections(&self.channel_voice);
        selected[read.index()] = selected[source.index()];
        let tunings = Tunings {
            store: &self.store,
            selected,
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
        };
        let events = self.channel_voice.copy_channel(from, to, |channel, key| {
            tunings.key_tuning(channel, key).total()
        });
        for &event in events {
            self.out.push(Event::ChannelVoice(event));
            if let channel_voice::Event::Note(event) = event {
                track(&mut self.sounding, tunings, event);
            }
        }
        self.retune(TuningPart::Program, |note, _| note == read);
        &self.out
    }

    /// Returns the registered parameter the MIDI 1.0 input of `channel` has selected
    /// ([`channel_voice::Receiver::selected_registered`](tutti_ump::receiver::Receiver::selected_registered)).
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    #[must_use]
    pub fn selected_registered(&self, channel: MidiChannel) -> Option<Rpn> {
        self.channel_voice.selected_registered(channel)
    }

    /// Replaces the Master Volume, Balance and Tuning, for code that keeps some of them across a
    /// [`reset`](Self::reset).
    ///
    /// It reports a [`channel_voice::Event::ChannelPitch`] for each channel whose pitch moves with
    /// it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_ump::receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial, Semitones::new(48.0));
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// use tutti_midi1::U14;
    /// use tutti_universal_sysex::device_control::master::Master;
    ///
    /// let mut master = Master::new();
    /// master.set_coarse_tuning(U7::new(65).unwrap()); // one semitone up
    /// master.set_fine_tuning(U14::CENTER);
    /// // All sixteen channels are tuned, so each reports its new pitch.
    /// assert_eq!(receiver.set_master(master).len(), 16);
    /// ```
    pub fn set_master(&mut self, master: Master) -> &[Event<Id>] {
        self.out.clear();
        let before = self.master.tuning();
        self.master = master;
        if master.tuning() != before {
            self.master_tuning_moved();
        }
        &self.out
    }

    /// Moves every note of `channel` by `pitch` more, for a controller routed to Pitch Control
    /// ([`channel_voice::Receiver::set_pitch_control`](tutti_ump::receiver::Receiver::set_pitch_control)).
    ///
    /// [`reset`](Self::reset) returns it to 0.
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn set_pitch_control(&mut self, channel: MidiChannel, pitch: Semitones) -> &[Event<Id>] {
        self.out.clear();
        let events = self.channel_voice.set_pitch_control(channel, pitch);
        self.out
            .extend(events.iter().map(|&event| Event::ChannelVoice(event)));
        &self.out
    }

    /// Turns off every voice of every channel
    /// ([`channel_voice::Receiver::turn_voices_off`](tutti_ump::receiver::Receiver::turn_voices_off)).
    pub fn turn_voices_off(&mut self) -> &[Event<Id>] {
        self.out.clear();
        let events = self.channel_voice.turn_voices_off();
        self.out
            .extend(events.iter().map(|&event| Event::ChannelVoice(event)));
        &self.out
    }

    /// Returns a snapshot of everything but the notes, for [`restore`](Self::restore).
    ///
    /// It allocates a copy of the tuning programs. A Universal message reaches this receiver whole,
    /// so the snapshot is never taken part way through one; a half-received message belongs to the
    /// [`universal::Reader`] ([`is_receiving`](universal::Reader::is_receiving)).
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        let Self {
            config: _,
            channel_voice,
            store,
            master,
            tuned,
            equal_tempered,
            sounding: _,
            out: _,
        } = self;
        Checkpoint {
            channel_voice: channel_voice.checkpoint(),
            store: store.clone(),
            master: *master,
            tuned: *tuned,
            equal_tempered: *equal_tempered,
        }
    }

    /// Stops every note and puts the receiver back as `checkpoint` recorded it.
    ///
    /// Each event is a [`Stop`](tutti_midi1::receiver::Event::Stop). [`losses`](Self::losses) stay,
    /// and nothing allocates.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityMismatch`], changing nothing, if the checkpoint's receiver had a different
    /// tuning capacity.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_ump::receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial, Semitones::new(48.0));
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// let checkpoint = receiver.checkpoint();
    /// let parser = receiver.parser_state();
    /// # let _ = (first, key);
    /// assert!(receiver.restore(&checkpoint).is_ok());
    /// receiver.restore_parser_state(&parser);
    /// ```
    pub fn restore(&mut self, checkpoint: &Checkpoint) -> Result<&[Event<Id>], CapacityMismatch> {
        let Checkpoint {
            channel_voice,
            store,
            master,
            tuned,
            equal_tempered,
        } = checkpoint;
        if !self.store.restore(store) {
            return Err(CapacityMismatch {
                checkpoint: store.capacity(),
                receiver: self.store.capacity(),
            });
        }
        self.out.clear();
        let stops = self.channel_voice.restore(channel_voice);
        self.out
            .extend(stops.iter().map(|&event| Event::ChannelVoice(event)));
        self.master = *master;
        self.tuned = *tuned;
        self.equal_tempered = *equal_tempered;
        self.sounding.clear();
        Ok(&self.out)
    }

    /// Forgets every note, key and pedal position, and keeps everything else.
    pub fn forget_notes(&mut self) {
        self.channel_voice.forget_notes();
        self.sounding.clear();
    }

    /// Puts the device back to its initial status, as General MIDI 2 asks of System On.
    ///
    /// See [the module docs](self#system-on). The notes, pedals and controllers are reset
    /// ([`channel_voice::Receiver::reset`](tutti_ump::receiver::Receiver::reset)), the Master
    /// settings go to their defaults for every ID, Scale/Octave offsets are removed and every
    /// channel plays equal temperament. The tuning programs and names, the
    /// [tuned channels](Self::tuned_channels) and [`losses`](Self::losses) stay.
    pub fn reset(&mut self) {
        self.channel_voice.reset();
        self.sounding.clear();
        self.store.clear_offsets();
        self.master = Master::new();
        self.equal_tempered = MidiChannel::all().collect();
    }

    /// Returns the underlying receiver: keys, pedals, controllers, and every note's and channel's
    /// pitch.
    #[must_use]
    pub fn channel_voice_receiver(&self) -> &channel_voice::Receiver<Id> {
        &self.channel_voice
    }

    /// Returns the tuning programs and Scale/Octave offsets.
    #[must_use]
    pub fn tuning(&self) -> &Store {
        &self.store
    }

    /// Stores `table` as program `program` of `bank`, moving no sounding note
    /// ([`Store::set_table`]).
    ///
    /// See the example of [`set_name`](Self::set_name).
    ///
    /// # Errors
    ///
    /// Returns [`NoSuchTuning`] if there is no room for that bank or program.
    pub fn set_table(
        &mut self,
        bank: U7,
        program: U7,
        table: KeyTable,
    ) -> Result<(), NoSuchTuning> {
        self.store.set_table(bank, program, table)?;
        self.end_equal_temperament_after_store(Some(Changed::Program { bank, program }), None);
        Ok(())
    }

    /// Names program `program` of `bank`, the name a dump of it carries ([`Store::set_name`]).
    ///
    /// # Errors
    ///
    /// Returns [`NoSuchTuning`] if there is no room for that bank or program.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::controller_state::InitialValues;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_ump::receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(),
    /// #     pan: U7::new(64).unwrap(),
    /// #     expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(),
    /// #     chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0),
    /// #     modulation_range: Cents::new(50.0),
    /// # };
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial, Semitones::new(48.0));
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// use tutti_universal_sysex::tuning::{FrequencyData, KeyTable, Name};
    ///
    /// let up = NoteNumber::new(61).unwrap();
    /// let table = KeyTable::new([FrequencyData::equal_tempered(up); 128]);
    /// receiver.set_table(U7::MIN, U7::MIN, table).unwrap();
    /// let name = Name::new([U7::new(b'A').unwrap(); 16]);
    /// receiver.set_name(U7::MIN, U7::MIN, name).unwrap();
    /// // A note struck now at key 60 sounds at key 61.
    /// assert_eq!(receiver.key_tuning(first, key).get(), 1.0);
    /// ```
    pub fn set_name(&mut self, bank: U7, program: U7, name: Name) -> Result<(), NoSuchTuning> {
        self.store.set_name(bank, program, name)
    }

    /// Returns the channels still in equal temperament after a [`reset`](Self::reset).
    ///
    /// These have not selected a tuning, and nothing has been stored into program 0 of bank 0
    /// since.
    #[must_use]
    pub fn equal_tempered(&self) -> Set<MidiChannel> {
        self.equal_tempered
    }

    /// Returns the Master Volume, Balance and Tuning.
    #[must_use]
    pub fn master(&self) -> &Master {
        &self.master
    }

    /// Returns how far the key of note `id` sounds from equal temperament.
    ///
    /// Returns `None` for a note not sounding here: not started, ended or stopped.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn note_tuning(&self, id: Id) -> Option<Semitones> {
        self.sounding
            .iter()
            .find(|note| note.id == id)
            .map(|note| note.tuning.total())
    }

    /// Returns how far a note struck now at `key` on `channel` would sound from equal temperament.
    ///
    /// A glide from that key starts there.
    ///
    /// See the example of [`set_name`](Self::set_name).
    #[must_use]
    pub fn key_tuning(&self, channel: MidiChannel, key: NoteNumber) -> Semitones {
        Tunings {
            store: &self.store,
            selected: selections(&self.channel_voice),
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
        }
        .key_tuning(channel, key)
        .total()
    }

    /// Returns the total of what could not be kept.
    ///
    /// It counts tuning messages and selections [refused](Losses::refused) for a missing bank or
    /// program, and what the underlying receiver lost
    /// ([`channel_voice::Receiver::losses`](tutti_ump::receiver::Receiver::losses)).
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut losses = self.store.losses();
        losses += self.channel_voice.losses();
        losses
    }

    /// Whether `message`, read on `channel`, is a Tuning Program or Bank Select that the store
    /// takes (`Ok`) or refuses (`Err`, counted); `None` for any other message.
    fn apply_selection(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
    ) -> Option<Result<(), ()>> {
        let (controller, value) = match message {
            ChannelVoice::RegisteredController { controller, value } => (controller, value),
            ChannelVoice::RelativeRegisteredController { controller, data } => (
                controller,
                self.channel_voice
                    .channel(channel)
                    .relative_value(controller, data)?,
            ),
            _ => return None,
        };
        // The number is the top 7 bits (M2-104 section 7.4.7.1).
        let number = DataEntry::from(value).msb();
        let taken = match controller {
            Rpn::TUNING_PROGRAM_SELECT => self.store.select_program(number),
            Rpn::TUNING_BANK_SELECT => self.store.select_bank(number),
            _ => return None,
        };
        Some(if taken { Ok(()) } else { Err(()) })
    }

    /// The dump that answers a request sent to `to` for `program`, of `bank` if the request
    /// named one.
    fn dump_reply(&mut self, to: Recipient, bank: Option<U7>, program: U7) -> Option<Addressed> {
        let device = Recipient::Device(self.config.device);
        if to != Recipient::AllCall && to != device {
            return None;
        }
        let (name, table) = self.store.requested(bank.unwrap_or(U7::MIN), program)?;
        let dump = match bank {
            None => NonRealTime::BulkDumpReply {
                program,
                name,
                table,
            },
            Some(bank) => NonRealTime::KeyBasedTuningDump {
                bank,
                program,
                name,
                table,
            },
        };
        Some(Addressed {
            device_id: device,
            message: Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(dump)),
        })
    }

    fn apply_device_control(&mut self, recipient: Recipient, message: device_control::Message) {
        match message {
            device_control::Message::MasterVolume(volume) => {
                self.master.set_volume(recipient, volume);
            }
            device_control::Message::MasterBalance(balance) => {
                self.master.set_balance(recipient, balance);
            }
            device_control::Message::MasterFineTuning(fine) => {
                self.master.set_fine_tuning(fine);
                self.master_tuning_moved();
            }
            device_control::Message::MasterCoarseTuning(coarse) => {
                self.master.set_coarse_tuning(coarse);
                self.master_tuning_moved();
            }
            // CA-024's effect parameters are the instrument's effects'.
            device_control::Message::GlobalParameterControl(_) => {}
        }
    }

    fn master_tuning_moved(&mut self) {
        let events = self
            .channel_voice
            .set_master_tuning(self.master.tuning(), self.tuned);
        self.out
            .extend(events.iter().map(|&event| Event::ChannelVoice(event)));
    }

    /// A store into program 0 of bank 0 ends the equal temperament a reset gave the channels on
    /// it. `changes` are a Single Note Tuning Change's: one that names no frequency stores
    /// nothing.
    fn end_equal_temperament_after_store(
        &mut self,
        changed: Option<Changed>,
        changes: Option<&KeyChanges>,
    ) {
        let first = Changed::Program {
            bank: U7::MIN,
            program: U7::MIN,
        };
        let names_none = changes.is_some_and(|changes| {
            changes
                .as_slice()
                .iter()
                .all(|change| change.frequency.is_no_change())
        });
        if changed == Some(first) && !names_none {
            self.equal_tempered.clear();
        }
    }

    /// Stores what a real-time message carries, and moves the sounding notes it names.
    fn apply_real_time_tuning(&mut self, message: &RealTime) {
        let changed = self.store.apply_real_time(message);
        self.end_equal_temperament_after_store(changed, key_changes(message));
        match changed {
            Some(Changed::Program { bank, program }) => {
                let Some(changes) = key_changes(message) else {
                    return;
                };
                let selected = selections(&self.channel_voice);
                self.retune(TuningPart::Program, |channel, key| {
                    selected[channel.index()] == (bank, program)
                        && changes
                            .as_slice()
                            .iter()
                            .any(|change| change.key == key && !change.frequency.is_no_change())
                });
            }
            Some(Changed::Channels(channels)) => {
                self.retune(TuningPart::ScaleOctave, |channel, _| {
                    channels.contains(channel)
                });
            }
            None => {}
        }
    }

    /// Moves `part` of the tuning of the sounding notes `which` picks to what the store now
    /// has for their keys, and says each that moved.
    fn retune(&mut self, part: TuningPart, which: impl Fn(MidiChannel, NoteNumber) -> bool) {
        let tunings = Tunings {
            store: &self.store,
            selected: selections(&self.channel_voice),
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
        };
        for note in &mut self.sounding {
            if !which(note.channel, note.key) {
                continue;
            }
            let before = note.tuning.total();
            let now = tunings.key_tuning(note.channel, note.key);
            match part {
                TuningPart::Program => note.tuning.program = now.program,
                TuningPart::ScaleOctave => note.tuning.scale_octave = now.scale_octave,
            }
            let tuning = note.tuning.total();
            if tuning != before || note.apart {
                note.apart = false;
                self.out.push(Event::Retune {
                    id: note.id,
                    tuning,
                });
                let events = self.channel_voice.retune(note.id, tuning);
                self.out
                    .extend(events.iter().map(|&event| Event::ChannelVoice(event)));
            }
        }
    }
}

/// The keys a Single Note Tuning Change names, or `None` for a message of another kind.
fn key_changes(message: &RealTime) -> Option<&KeyChanges> {
    match message {
        RealTime::NoteChange { changes, .. } => Some(changes),
        RealTime::SingleNoteTuningChangeWithBank(change) => Some(&change.changes),
        RealTime::ScaleOctaveTuning1Byte(_) | RealTime::ScaleOctaveTuning2Byte(_) => None,
    }
}

/// The tuning bank and program each channel has selected.
fn selections<Id: Copy + Eq>(channel_voice: &channel_voice::Receiver<Id>) -> [(U7, U7); 16] {
    let mut selected = [(U7::MIN, U7::MIN); 16];
    for channel in MidiChannel::all() {
        let state = channel_voice.channel(channel);
        selected[channel.index()] = (state.tuning_bank(), state.tuning_program());
    }
    selected
}

/// Keeps the tuning of the notes a note event leaves with a sound.
fn track<Id: Copy + Eq>(
    sounding: &mut Vec<Sounding<Id>>,
    tunings: Tunings<'_>,
    event: midi1::Event<Id, NoteData>,
) {
    let note = match event {
        midi1::Event::Start(note) => note,
        // What `from` sounded may still be fading.
        midi1::Event::Retarget { from, to } | midi1::Event::Retrigger { from, to } => {
            for note in sounding.iter_mut() {
                note.moved_away |= note.id == from;
            }
            to
        }
        midi1::Event::Stop(id) => {
            sounding.retain(|note| note.id != id);
            return;
        }
        midi1::Event::Release { .. } | midi1::Event::Recapture(_) => return,
    };
    let tuning = tunings.key_tuning(note.channel, note.key);
    // A key returned to is the same strike: its tail keeps the tuning it sounded at, and
    // the id the two share is told of the next message that names it, whatever that leaves
    // of the new attack's.
    let apart = sounding
        .iter()
        .find(|kept| kept.id == note.id)
        .is_some_and(|tail| tail.apart || tail.tuning.total() != tuning.total());
    sounding.retain(|kept| kept.id != note.id);
    // At most one for each note the note receiver keeps has not moved away, so a full table
    // has one that has.
    if sounding.len() == sounding.capacity() {
        let oldest = sounding.iter().position(|note| note.moved_away);
        sounding.remove(oldest.unwrap_or(0));
    }
    sounding.push(Sounding {
        id: note.id,
        channel: note.channel,
        key: note.key,
        tuning,
        moved_away: false,
        apart,
    });
}
