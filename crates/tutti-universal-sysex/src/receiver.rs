//! Plays notes at the right pitch when tuning messages arrive: the MIDI Tuning Standard (MIDI
//! Tuning Updated Specification with CA-020, CA-021 and RP-020) and the Master Tuning (CA-025).
//!
//! [`Receiver`] sits on top of [`tutti_midi_receiver::Receiver`]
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
//! [`receive_universal`](Receiver::receive_universal) returns the answer, which
//! you send ([`Addressed::payload`]).
//!
//! The request with a bank byte gets a Key-Based Tuning Dump, its bank form (p.4). The dump carries
//! this device's ID, the program's name and its 128 pitches, with the XOR checksum (p.6). A "no
//! change" word you stored is sent as equal temperament, the pitch the key plays (p.2). No
//! Scale/Octave offset, channel tuning or Master Tuning is in it: the request names no channel,
//! and a dump loaded back would tune twice.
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
//! # Controller Destination Setting
//!
//! A message routes a channel's Channel Pressure, its Poly Pressure or one of its Control Changes
//! to sound parameters (CA-022), and
//! [`controller_destinations`](Receiver::controller_destinations) says what a channel has. The
//! ranges are those of General MIDI 2 section 4.6, and so is what a routed controller does:
//! only what its message says. Its position is kept with the routing and it stops doing its own
//! job, so a routed Channel Volume leaves the volume where it was. A pedal let up is still let
//! up. A message for another controller returns the one before to its default.
//!
//! **Pitch Control is applied here.** Channel Pressure and the controller move the channel's
//! pitch, and Poly Pressure the pitch of its own note, each its range times its position, evenly.
//! The other parameters are your instrument's to apply.
//!
//! # System On
//!
//! [`reset`](Receiver::reset) does what General MIDI 2 asks of System On: the initial status (GM2
//! section 4.9.1, p.22). The Master Volume, Balance and Tuning go back to their defaults, whichever
//! ID they were sent to (sections 4.1 to 4.3, p.16). Every channel plays equal temperament (section
//! 2.7.1.1, p.3). No channel is routed to anything.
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

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::num::NonZeroUsize;

use tutti_midi_receiver::{self as channel_voice, NoteData, ParserState};
use tutti_midi_receiver::{ChannelItem, ChannelSettings, LiftedPedals};
use tutti_midi_receiver::{Event, NotePitch, PerNote, ValuePool};
use tutti_midi_receiver::{PutBack, PutBacks, ReportState, ResetList, ResetLists};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::control_change::SWITCH_CONTROLLERS;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_midi1::parameter_number::{DataEntry, PitchBendSensitivity, Rpn};
use tutti_midi1::receiver as midi1;
use tutti_midi1::system::Common;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::Group;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_ump::midi2::{ChannelVoice, ControlValue};
use tutti_units::{Losses, Semitones};

use crate::device_control::{
    self,
    master::{Master, MasterSettings},
};
use crate::scalable_polyphony::{MipTable, MipValue};
use crate::tuning::{
    Capacity, Changed, KeyChanges, KeyTable, Name, NoSuchTuning, NonRealTime, RealTime, Store,
};
use crate::{Addressed, DeviceId, Recipient, Universal, general_information, universal};

mod chase;
mod device;
mod keys;
mod routes;

pub use chase::{ChaseCursor, ChaseRecord, SCALE_OCTAVE_PACKETS, TUNING_DUMP_PACKETS};
pub use device::{DLS_CHANNEL_PRIORITY, DLS_POWER_ON, DLS_RESET, Dls};
pub use keys::KeyValueCapacity;
use routes::{Route, RoutedPitch};

/// What a [`Receiver`] is built with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// Settings of the underlying receiver of Channel Voice messages.
    pub channel_voice: channel_voice::Config,
    /// How many tuning banks, and programs in each, to make room for.
    pub tuning: Capacity,
    /// How many values of single keys to make room for (CA-023).
    pub key_values: KeyValueCapacity,
    /// How many notes at once the instrument sounds, which a Scalable Polyphony table mutes
    /// channels by. 127 at first, which no value of a table is above.
    pub polyphony: MipValue,
    /// This device's ID, sent in its replies.
    pub device: DeviceId,
    /// Who the device says it is when asked by an Identity Request. With `None` it answers
    /// none.
    pub identity: Option<IdentityReply>,
}

impl Config {
    /// Creates a configuration for the device [`DeviceId::DEFAULT`].
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::{U7, receiver as midi1};
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver as channel_voice;
    /// use tutti_units::{Cents, Semitones};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::receiver::Config;
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// // The controller values a channel starts with, here those of General MIDI.
    /// let initial = ChannelSettings::DEFAULT;
    /// let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// let channel = channel_voice::Config::new(notes, initial);
    /// let config = Config::new(channel, Capacity::DEFAULT).with_device(DeviceId::new(5).unwrap());
    /// assert_eq!(config.device.get(), 5);
    /// ```
    #[must_use]
    pub const fn new(channel_voice: channel_voice::Config, tuning: Capacity) -> Self {
        Self {
            channel_voice,
            tuning,
            key_values: KeyValueCapacity::DEFAULT,
            polyphony: MipValue::MAX,
            device: DeviceId::DEFAULT,
            identity: None,
        }
    }

    /// Returns the most packets [`Receiver::chase`] writes: the channel voice receiver's
    /// [`chase_messages`](channel_voice::Config::chase_messages), a dump for each tuning program
    /// there is room for, two packets for each key-based value there is room for, and what the
    /// sixteen channels and the device take besides.
    ///
    /// See the example on [`Receiver::chase`].
    #[must_use]
    pub const fn chase_messages(&self) -> usize {
        // Per channel, three Controller Destination Settings of at most 3 packets, the routed
        // controller's value and position of at most 2 each, and a Scale/Octave Tuning.
        const CHANNEL: usize = 3 * 3 + 2 * 2 + SCALE_OCTAVE_PACKETS;
        // Three DLS messages, six Master messages and a Scalable Polyphony table of 16 channels.
        const DEVICE: usize = 3 + 6 + 6;
        let programs = self.tuning.banks().get() as usize * self.tuning.programs().get() as usize;
        self.channel_voice.chase_messages()
            + programs * TUNING_DUMP_PACKETS
            + 2 * self.key_values.get() as usize
            + 16 * CHANNEL
            + DEVICE
    }

    /// Returns the configuration for device `device`, the ID its [`universal::Reader`] reads for.
    ///
    /// See the example of [`new`](Self::new).
    #[must_use]
    pub const fn with_device(mut self, device: DeviceId) -> Self {
        self.device = device;
        self
    }

    /// Returns the configuration of a device that answers an Identity Request with `identity`.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::device_inquiry::IdentityReply;
    /// use tutti_midi1::receiver as midi1;
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver as channel_voice;
    /// use tutti_universal_sysex::receiver::Config;
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// let channel = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// let identity = IdentityReply::MIDI2_NON_COMMERCIAL;
    /// let config = Config::new(channel, Capacity::DEFAULT).with_identity(identity);
    /// assert_eq!(config.identity, Some(identity));
    /// ```
    #[must_use]
    pub const fn with_identity(mut self, identity: IdentityReply) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Returns the most events one call of the receiver reports, to size your own buffer.
    ///
    /// That is the channel voice receiver's
    /// ([`channel_voice::Config::max_events`](tutti_midi_receiver::Config::max_events)) plus, for
    /// every note whose tuning is kept, a retune.
    #[must_use]
    pub const fn max_events(&self) -> usize {
        self.channel_voice.max_events()
            + sounding_capacity(self.channel_voice.channel_notes.notes.get())
    }
}

/// What changed, taken by [`Receiver::take_changes`].
///
/// It builds up over every message since the last take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Changes {
    /// The channel voice receiver's.
    pub base: channel_voice::Changes,
    /// A [`master`](Receiver::master) setting was given.
    pub master: bool,
    /// A tuning was stored, selected or cleared.
    pub tuning: bool,
    /// The channels whose [`controller_destinations`](Receiver::controller_destinations) a
    /// message gave, or whose routed controller it moved.
    pub routes: Set<MidiChannel>,
    /// The channels where a key's [value](Receiver::key_value) was given or taken away.
    pub keys: Set<MidiChannel>,
    /// The [`dls`](Receiver::dls) mode was told.
    pub dls: bool,
    /// A Scalable Polyphony table was taken, so which channels are
    /// [muted](Receiver::is_muted) may differ.
    pub mip: bool,
}

/// What messages said of settings that are kept nowhere else as said: a value said can be the
/// one a new receiver has, and a chase to an instrument with an unknown start writes it all the
/// same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Told {
    /// DLS On or Off.
    dls: bool,
    /// DLS Voice Allocation On or Off.
    voice_allocation: bool,
    /// The channels a Scale/Octave Tuning named.
    scale_octave: Set<MidiChannel>,
    /// The channels whose routing of Channel Pressure was given.
    channel_pressure: Set<MidiChannel>,
    /// The channels whose routing of Polyphonic Key Pressure was given.
    poly_pressure: Set<MidiChannel>,
    /// The channels whose routed controller a message moved.
    position: Set<MidiChannel>,
    /// What a record was made to forget ([`Checkpoint::forget_channel`]) and has not been sent
    /// since: the routed controller's route and its position, and each key's values. None has a mark of having been told, so these say which is not to be trusted.
    unsure_routes: Set<MidiChannel>,
    unsure_positions: Set<MidiChannel>,
    unsure_keys: [Set<NoteNumber>; 16],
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
///
/// As a record of what a paced chase told a target, it counts every message sent as taken. A
/// MIDI 1.0 target that does not read Non-Registered Parameter Numbers
/// ([`channel_voice::Config::reads_nrpn`], off unless asked for) drops those all the same.
#[derive(Clone, Debug)]
pub struct Checkpoint {
    /// A receiver that keeps no note, so that a message is read in one place.
    record: Box<Receiver<u8>>,
}

/// Two records are equal when a chase reads them alike.
impl PartialEq for Checkpoint {
    /// It allocates, as [`Checkpoint::new`] does: compare records on the control side.
    fn eq(&self, other: &Self) -> bool {
        // Every field is named, so that a new one does not compile until it is placed here.
        let Receiver {
            config: _,
            channel_voice,
            store,
            master,
            master_stated,
            told,
            tuned,
            equal_tempered,
            routes,
            routed,
            routed_pitch,
            keys,
            keyed,
            refused_key_values: _,
            dls,
            mip,
            app_lists: _,
            sounding: _,
            out: _,
            given: _,
            changes: _,
        } = &*self.record;
        let that = &*other.record;
        channel_voice.checkpoint() == that.channel_voice.checkpoint()
            && store.has_same_tunings(&that.store)
            && *master == that.master
            && *master_stated == that.master_stated
            && *told == that.told
            && *tuned == that.tuned
            && *equal_tempered == that.equal_tempered
            && *routes == that.routes
            && *routed == that.routed
            && *routed_pitch == that.routed_pitch
            && *keys == that.keys
            && *keyed == that.keyed
            && *dls == that.dls
            && *mip == that.mip
    }
}

impl Checkpoint {
    /// Makes this the record of a target that was just reset: what [`new`](Self::new) makes,
    /// in the room it already has. It does not allocate. The Reset All Controllers lists set
    /// with [`set_reset_lists`](Self::set_reset_lists), which no message changes, stay.
    ///
    /// What [`set_start`](Self::set_start) said is lost with it: say it again afterwards.
    ///
    /// For a target that others have sent to since, which may stand anywhere, call
    /// [`forget_instrument`](Self::forget_instrument) in its place.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// # use tutti_universal_sysex::receiver::{Checkpoint, Config};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// sent.record_sent(MidiChannel::MIN, ChannelVoice::control_change(volume, ControlValue::MIN));
    /// sent.reset();
    /// assert!(sent == Checkpoint::new(config));
    /// ```
    pub fn reset(&mut self) {
        let channel_voice = &mut self.record.channel_voice;
        // What the target has had stays had.
        let had = *channel_voice.put_backs();
        channel_voice.reset();
        channel_voice.set_put_backs(had);
        self.reset_all_but_channel_voice();
    }

    /// [`reset`](Self::reset), of all but the record of the channel voice messages.
    fn reset_all_but_channel_voice(&mut self) {
        // Every field is named, so that a new one does not compile until it is placed here.
        let Receiver {
            config: _,
            channel_voice: _,
            store,
            master,
            master_stated,
            told,
            tuned,
            equal_tempered,
            routes,
            routed,
            routed_pitch,
            keys,
            keyed,
            refused_key_values: _,
            dls,
            mip,
            app_lists: _,
            sounding,
            out,
            given,
            changes,
        } = &mut *self.record;
        store.clear();
        *master = Master::new();
        *master_stated = MasterSettings::default();
        *told = Told::default();
        *tuned = MidiChannel::all().collect();
        *equal_tempered = Set::masked(0);
        *routes = [Route::default(); 16];
        *routed = MidiChannel::all().collect();
        *routed_pitch = [RoutedPitch::NONE; 16];
        keys.clear_all();
        *keyed = MidiChannel::all().collect();
        *dls = Dls::Off;
        *mip = None;
        sounding.clear();
        out.clear();
        *given = 0;
        *changes = Changes::default();
        self.record.follow_dls_lists();
    }

    /// Makes the record of a target that was told nothing: a receiver of `config` with no
    /// notes. It allocates what one does.
    ///
    /// For an instrument that another song may have left anywhere, use
    /// [`for_unknown_instrument`](Self::for_unknown_instrument). `new` there gives no error and no
    /// count: the chase can only leave out what the source was told at a start value.
    ///
    /// # Examples
    ///
    /// See the example on [`record_sent`](Self::record_sent).
    #[must_use]
    pub fn new(config: Config) -> Self {
        let mut notes = config;
        notes.channel_voice.channel_notes.notes = NonZeroUsize::MIN;
        let mut record = Box::new(Receiver::new(Group::MIN, notes));
        record.channel_voice = *channel_voice::Checkpoint::new(config.channel_voice).into_record();
        Self { record }
    }

    /// Creates the record of an instrument that may stand anywhere, as
    /// [`channel_voice::Checkpoint::for_unknown_instrument`] does for the channels: a chase to it
    /// writes all the source was told, also at the value a receiver starts with. A DLS On,
    /// which puts the channels back, is sent again, ahead of the values, where the source was
    /// told more of them than the record was sent. Keep one record for one source.
    ///
    /// What the source never was told stays as the instrument has it. So does the value a
    /// controller has on its own job where the target routes it already: what is written to it
    /// there is its routed position.
    ///
    /// A player that takes [`new`](Self::new) in its place gets no error and no count: its chase
    /// can leave out what was told at a start value.
    #[must_use]
    pub fn for_unknown_instrument(config: Config) -> Self {
        let mut checkpoint = Self::new(config);
        checkpoint.record.channel_voice =
            *channel_voice::Checkpoint::for_unknown_instrument(config.channel_voice).into_record();
        checkpoint
    }

    /// Forgets all the target was sent, as something else may have sent to it since: the record
    /// is then that of [`for_unknown_instrument`](Self::for_unknown_instrument), and the next
    /// chase writes all the source was told. It allocates nothing.
    ///
    /// The configuration, the Reset All Controllers lists and the losses stay, as
    /// [`reset`](Self::reset) keeps them. Unlike `reset`, it also forgets how many messages
    /// that put values back the target was sent, so those are sent again. Begin
    /// a new [`ChaseCursor`] for the next chase, and a new
    /// [`universal::Reader`] for what you send: a System Exclusive
    /// message open in the old one would go on into the forgotten record.
    ///
    /// What the record held of the target is gone, so a chase to the start has nothing of it to
    /// return. Where only one channel changed, [`forget_channel`](Self::forget_channel) keeps
    /// the rest.
    ///
    /// What [`set_start`](Self::set_start) said is lost with it: say it again afterwards.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_universal_sysex::receiver::{Checkpoint, Config};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// sent.forget_instrument();
    /// assert!(sent == Checkpoint::for_unknown_instrument(config));
    /// ```
    pub fn forget_instrument(&mut self) {
        self.record.channel_voice.forget_instrument();
        self.reset_all_but_channel_voice();
    }

    /// Reads a MIDI 1.0 message the way the target's [`Receiver::translate`] does, and returns
    /// the MIDI 2.0 message to give [`record_sent`](Self::record_sent).
    ///
    /// The record of a MIDI 1.0 target takes each channel voice message you send it through
    /// this first.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::channel_voice::Message;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_universal_sysex::receiver::{Checkpoint, Config};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// let message = Message::control_change(ControllerNumber::CHANNEL_VOLUME, U7::MAX);
    /// if let Some(message) = sent.translate(MidiChannel::MIN, message) {
    ///     sent.record_sent(MidiChannel::MIN, message);
    /// }
    /// ```
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        self.record.translate(channel, message)
    }

    /// Takes a channel voice message you sent the target of this record, on `channel`: a
    /// routed controller, its Reset All Controllers lists and a Program Change's end of the key
    /// values included, each as the target reads it.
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
    /// # use tutti_universal_sysex::receiver::{Checkpoint, Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # use core::ops::ControlFlow;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// source.receive(MidiChannel::MIN, bend, 1, |_| None);
    /// let mut sent = Checkpoint::new(config);
    /// sent.record_sent(MidiChannel::MIN, bend);
    /// let mut more = 0;
    /// source.chase_paced(&mut sent, &mut Default::default(), |_| {
    ///     more += 1;
    ///     ControlFlow::Continue(())
    /// })?;
    /// assert_eq!(more, 0);
    /// # Ok::<(), tutti_universal_sysex::receiver::CapacityMismatch>(())
    /// ```
    pub fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        self.record.receive(channel, message, 0, |_| None);
    }

    /// Takes a Universal message you sent the target of this record.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_universal_sysex::receiver::{Checkpoint, Config};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # use tutti_universal_sysex::universal::NonRealTime;
    /// # use tutti_universal_sysex::{Addressed, Recipient, Universal, dls};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// sent.record_sent_universal(&Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::NonRealTime(NonRealTime::Dls(dls::Message::On)),
    /// });
    /// ```
    pub fn record_sent_universal(&mut self, sent: &Addressed) {
        // A dump request's reply is the target's to make.
        let _ = self.record.receive_universal(*sent);
    }

    /// Forgets what the target's `channel` was told: for a channel that changed with no
    /// message to show it, as by hand at the instrument, or by a profile turned on. The next chase
    /// writes all the source was told there, its routings and key values among it
    /// ([`channel_voice::Receiver::forget_channel`](tutti_midi_receiver::Receiver::forget_channel)).
    /// Where anything may have changed, use [`forget_instrument`](Self::forget_instrument).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_universal_sysex::receiver::{Checkpoint, Config};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// sent.forget_channel(MidiChannel::MIN);
    /// assert!(sent != Checkpoint::new(config));
    /// ```
    pub fn forget_channel(&mut self, channel: MidiChannel) {
        let record = &mut *self.record;
        record.channel_voice.forget_channel(channel);
        let told = &mut record.told;
        told.scale_octave.remove(channel);
        told.channel_pressure.remove(channel);
        told.poly_pressure.remove(channel);
        told.position.remove(channel);
        told.unsure_routes.insert(channel);
        told.unsure_positions.insert(channel);
        told.unsure_keys[channel.index()] = (0..=127).filter_map(NoteNumber::new).collect();
    }

    /// Sets the Reset All Controllers lists the target's `channel` has of its own, as
    /// [`Receiver::set_reset_lists`] does.
    ///
    /// # Errors
    ///
    /// Gives back the third of `lists`, and changes nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::{ChannelSettings, ResetLists};
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_universal_sysex::receiver::{Checkpoint, Config};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// sent.set_reset_lists(MidiChannel::MIN, ResetLists::NONE)?;
    /// # Ok::<(), &tutti_midi_receiver::ResetList>(())
    /// ```
    pub fn set_reset_lists(
        &mut self,
        channel: MidiChannel,
        lists: ResetLists,
    ) -> Result<(), &'static ResetList> {
        self.record.set_reset_lists(channel, lists)
    }

    /// Says what the target's `channel` starts with, where that is not the configuration's
    /// start, as [`Receiver::set_start`] does
    /// ([`channel_voice::Checkpoint::set_start`](tutti_midi_receiver::Checkpoint::set_start)).
    pub fn set_start(&mut self, channel: MidiChannel, start: &ChannelSettings) {
        self.record.set_start(channel, start);
    }

    /// Returns the values [`record_sent`](Self::record_sent),
    /// [`record_sent_universal`](Self::record_sent_universal) and a chase found no room for.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_universal_sysex::receiver::{Checkpoint, Config};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// assert_eq!(Checkpoint::new(config).losses(), Default::default());
    /// ```
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.record.losses()
    }

    /// Returns the receiver that keeps what the target was told, for a layer that reads each
    /// message with rules of its own. It has room for one note.
    pub fn record_mut(&mut self) -> &mut Receiver<u8> {
        &mut self.record
    }
}

/// A [`Checkpoint`] from a receiver with other room; nothing was restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum CapacityMismatch {
    /// The tuning store has another size.
    #[error("the checkpoint holds tunings of another capacity than the receiver's")]
    Tuning {
        /// The capacity the checkpoint was taken with.
        checkpoint: Capacity,
        /// The capacity of this receiver.
        receiver: Capacity,
    },
    /// The checkpoint has room for another number of keys' values.
    #[error("the checkpoint holds key values of another capacity than the receiver's")]
    KeyValues {
        /// What the checkpoint was made with.
        checkpoint: KeyValueCapacity,
        /// What the receiver was made with.
        receiver: KeyValueCapacity,
    },
    /// The channels' parameters or per-note values have another room.
    #[error(transparent)]
    ChannelVoice(#[from] channel_voice::CapacityMismatch),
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
/// use tutti_midi_receiver::ChannelSettings;
/// use tutti_ump::midi2::{RegisteredPerNoteController, ChannelVoice, Velocity};
/// use tutti_midi_receiver as channel_voice;
/// use tutti_units::{Cents, Semitones};
/// use tutti_universal_sysex::receiver::{Config, Receiver};
/// use tutti_universal_sysex::tuning::{Capacity, FrequencyData, KeyChange, KeyChanges, RealTime};
/// use tutti_universal_sysex::{Addressed, Recipient, Universal, universal};
///
/// let channel_config = channel_voice::Config::new(
///     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
///     ChannelSettings::DEFAULT,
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
    /// The Master settings a message gave, also at the value they start with.
    master_stated: MasterSettings,
    told: Told,
    tuned: Set<MidiChannel>,
    /// The channels on program 0 of bank 0 by a [`reset`](Receiver::reset), which has not been
    /// stored into since: they play equal temperament.
    equal_tempered: Set<MidiChannel>,
    routes: [Route; 16],
    /// The channels that take a Controller Destination Setting.
    routed: Set<MidiChannel>,
    /// What the routings last gave the channel voice receiver.
    routed_pitch: [RoutedPitch; 16],
    /// The values of single keys, one list for each channel and key.
    keys: ValuePool,
    /// The channels that take a Key-Based Instrument Control message.
    keyed: Set<MidiChannel>,
    refused_key_values: Losses,
    dls: Dls,
    /// The last Scalable Polyphony table taken since a reset.
    mip: Option<MipTable>,
    /// Each channel's Reset All Controllers lists, as the app set them.
    app_lists: [ResetLists; 16],
    /// Oldest first.
    sounding: Vec<Sounding<Id>>,
    out: Vec<Event<Id>>,
    /// How many of `out` [`Receiver::next_event`] has given.
    given: usize,
    /// What changed since the last [`Receiver::take_changes`], without the channel voice
    /// receiver's part.
    changes: Changes,
}

/// The most notes whose tuning is kept.
const fn sounding_capacity(notes: usize) -> usize {
    notes * 2
}

impl<Id: Copy + Eq + core::hash::Hash> Clone for Receiver<Id> {
    /// The copy has the same room as the original, so it does not allocate later.
    // A derived clone would shrink the vectors, and a message would then allocate.
    fn clone(&self) -> Self {
        let mut out = Vec::with_capacity(self.out.capacity());
        out.extend_from_slice(&self.out);
        let mut sounding = Vec::with_capacity(self.sounding.capacity());
        sounding.extend_from_slice(&self.sounding);
        Self {
            config: self.config,
            channel_voice: self.channel_voice.clone(),
            store: self.store.clone(),
            master: self.master,
            master_stated: self.master_stated,
            told: self.told,
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
            routes: self.routes,
            routed: self.routed,
            routed_pitch: self.routed_pitch,
            keys: self.keys.clone(),
            keyed: self.keyed,
            refused_key_values: self.refused_key_values,
            dls: self.dls,
            mip: self.mip,
            app_lists: self.app_lists,
            sounding,
            out,
            given: self.given,
            changes: self.changes,
        }
    }
}

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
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
            master_stated: MasterSettings::default(),
            told: Told::default(),
            tuned: MidiChannel::all().collect(),
            equal_tempered: Set::masked(0),
            routes: [Route::default(); 16],
            routed: MidiChannel::all().collect(),
            routed_pitch: [RoutedPitch::NONE; 16],
            keys: keys::pool(config.key_values),
            keyed: MidiChannel::all().collect(),
            refused_key_values: Losses::ZERO,
            dls: Dls::Off,
            mip: None,
            app_lists: [ResetLists::NONE; 16],
            sounding: Vec::with_capacity(sounding_capacity(notes)),
            out: Vec::with_capacity(config.max_events()),
            given: 0,
            changes: Changes::default(),
        }
    }

    /// Returns what it was built with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
    }

    /// Returns where the MIDI 1.0 input stands
    /// ([`channel_voice::Receiver::parser_state`](tutti_midi_receiver::Receiver::parser_state)).
    #[must_use]
    pub fn parser_state(&self) -> ParserState {
        self.channel_voice.parser_state()
    }

    /// Puts the MIDI 1.0 input back where `state` was read
    /// ([`channel_voice::Receiver::restore_parser_state`](tutti_midi_receiver::Receiver::restore_parser_state)).
    ///
    /// See the example of [`restore`](Self::restore).
    pub fn restore_parser_state(&mut self, state: &ParserState) {
        self.channel_voice.restore_parser_state(state);
    }

    /// Turns a MIDI 1.0 message of `channel` into MIDI 2.0, for [`receive`](Self::receive)
    /// ([`channel_voice::Receiver::translate`](tutti_midi_receiver::Receiver::translate)).
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        // A routed Data Entry or High Resolution Velocity Prefix is no part of a sequence.
        if let midi1_voice::Message::ControlChange { controller, value } = message
            && self.is_routed_controller(channel, controller)
        {
            return Some(ChannelVoice::control_change(controller, value.into()));
        }
        self.channel_voice.translate(channel, message)
    }

    /// Returns the next thing to do, or `None` when the list is done.
    ///
    /// The calls that start a new list are the channel voice receiver's
    /// ([`channel_voice::Receiver::next_event`](tutti_midi_receiver::Receiver::next_event)),
    /// [`receive_universal`](Self::receive_universal),
    /// [`set_tuned_channels`](Self::set_tuned_channels) and [`set_master`](Self::set_master).
    /// Events not taken before it are gone, which can leave a voice sounding, so take them all
    /// after each such call:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = tutti_midi_receiver::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let key = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive(MidiChannel::MIN, on, 1, |_| None);
    /// let mut events = 0;
    /// while let Some(_event) = receiver.next_event() {
    ///     events += 1;
    /// }
    /// assert_eq!(events, 1);
    /// ```
    #[must_use = "an event not taken is lost at the next list"]
    pub fn next_event(&mut self) -> Option<Event<Id>> {
        let event = self.out.get(self.given).copied()?;
        self.given += 1;
        Some(event)
    }

    /// Returns what changed since the last call of this, and starts again from nothing.
    ///
    /// One message fills the events and the changes together: take the events first.
    ///
    /// In it is what a message gave or changed: one [`receive`](Self::receive),
    /// [`receive_universal`](Self::receive_universal) read or
    /// [`translate`](Self::translate) kept, a Reset All Controllers among them, and a
    /// [`set_master`](Self::set_master) that changed a setting, and a
    /// [`clear_tunings`](Self::clear_tunings) that cleared one, and what
    /// [`turn_voices_off`](Self::turn_voices_off),
    /// [`reset_controllers`](Self::reset_controllers) and
    /// [`set_pitch_bend_sensitivity`](Self::set_pitch_bend_sensitivity) change. Not in it is
    /// what your other calls did: after [`restore`](Self::restore), [`reset`](Self::reset),
    /// [`reset_channel`](Self::reset_channel), [`clear_channel`](Self::clear_channel) or
    /// [`return_item`](Self::return_item), read again what you keep.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = tutti_midi_receiver::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let changes = receiver.take_changes();
    /// assert!(!changes.master && !changes.tuning);
    /// ```
    pub fn take_changes(&mut self) -> Changes {
        let mut changes = core::mem::take(&mut self.changes);
        // With what this receiver changed of it by its own calls.
        let base = self.channel_voice.take_changes();
        changes.base.channels = changes.base.channels.union(base.channels);
        changes.base.items |= base.items;
        changes.base.controllers = changes.base.controllers.union(base.controllers);
        changes.base.parameters = changes.base.parameters.union(base.parameters);
        changes
    }

    /// Starts a new list of events.
    fn begin(&mut self) {
        self.out.clear();
        self.given = 0;
    }

    /// Moves the channel voice receiver's events to this list, and follows the notes they
    /// start and stop.
    fn take_events(&mut self) {
        let tunings = Tunings {
            store: &self.store,
            selected: selections(&self.channel_voice),
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
        };
        while let Some(event) = self.channel_voice.next_event() {
            self.out.push(event);
            if let Event::Note(event) = event {
                track(&mut self.sounding, tunings, event);
            }
        }
    }

    /// Reads one Channel Voice message of `channel`, a Note On as the note `id`.
    ///
    /// It does what [`channel_voice::Receiver::receive`](tutti_midi_receiver::Receiver::receive)
    /// does, and tunes: a note that starts takes its key's tuning, and a Tuning Program or Bank
    /// Select (RPN 00/03, 00/04, relative too) retunes the channel's sounding notes. See
    /// [the type's example](Self#examples).
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        self.begin();
        let mut reset = None;
        if let ChannelVoice::ControlChange { controller, value } = message {
            if self.take_routed(channel, controller, value) {
                return None;
            }
            // Read before the message can move the mode.
            let omni = self.channel_voice.channel_notes().is_omni_on(channel);
            if controller == ControllerNumber::RESET_ALL_CONTROLLERS && !omni {
                reset = Some(value);
            }
        }
        // SP-MIDI section 2.3.2: a muted channel starts no note and takes everything else.
        if matches!(message, ChannelVoice::NoteOn { .. }) && self.is_muted(channel) {
            return None;
        }
        let program = self.program(channel);
        let read = self.channel_voice.channel_notes().voice_channel(channel);
        let selected = match read {
            Some(read) => match self.apply_selection(read, message) {
                Some(Ok(())) => {
                    self.equal_tempered.remove(read);
                    self.changes.tuning = true;
                    Some(read)
                }
                // MTS: a number there is no program or bank for is ignored.
                Some(Err(())) => return None,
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
        let note = self.channel_voice.receive_tuned(
            channel,
            message,
            id,
            |channel, key| tunings.key_tuning(channel, key).total(),
            choose,
        );
        self.take_events();
        if let Some(read) = selected {
            self.retune(TuningPart::Program, |note, _| note == read);
        }
        if let Some(value) = reset {
            self.reset_position(channel, value);
            self.return_routed_pedal(channel);
        }
        if self.follow_program(channel, program) {
            self.changes.keys.insert(channel);
        }
        self.apply_routing(channel);
        note
    }

    /// Returns `item` of `channel` to the value it has in the channel's
    /// [start](channel_voice::Receiver::start), and returns what that does
    /// ([`channel_voice::Receiver::return_item`](tutti_midi_receiver::Receiver::return_item)).
    ///
    /// A note that a lifted pedal starts again takes its key's tuning.
    pub fn return_item(&mut self, channel: MidiChannel, item: ChannelItem) {
        self.begin();
        let start = *self.channel_voice.start(channel);
        if let ChannelItem::Controller(data) = item
            && self.is_routed_controller(channel, data.get())
        {
            self.return_position(channel, &start);
        }
        let program = self.program(channel);
        self.return_base_item(channel, item, &start);
        self.follow_program(channel, program);
        self.apply_routing(channel);
    }

    /// Puts a pedal that `channel` routes where the channel's start has it: it controls its
    /// destinations alone, and so moves no note (General MIDI 2 section 4.6.2).
    fn return_routed_pedal(&mut self, channel: MidiChannel) {
        let routed = self.controller_destinations(channel).control_change;
        let Some(number) = routed.and_then(|it| ControllerNumber::new(it.controller.get())) else {
            return;
        };
        let tunings = Tunings {
            store: &self.store,
            selected: selections(&self.channel_voice),
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
        };
        self.channel_voice
            .return_pedal(channel, number, |channel, key| {
                tunings.key_tuning(channel, key).total()
            });
        self.take_events();
    }

    /// The channel voice receiver's part of [`return_item`](Self::return_item), to the value
    /// `item` has in `values`.
    fn return_base_item(
        &mut self,
        channel: MidiChannel,
        item: ChannelItem,
        values: &ChannelSettings,
    ) {
        let tunings = Tunings {
            store: &self.store,
            selected: selections(&self.channel_voice),
            tuned: self.tuned,
            equal_tempered: self.equal_tempered,
        };
        self.channel_voice
            .return_item_to(channel, item, values, |channel, key| {
                tunings.key_tuning(channel, key).total()
            });
        self.take_events();
    }

    /// Reads one Universal message for this device, as a [`universal::Reader`] returns it.
    ///
    /// - **Master Fine and Coarse Tuning** (CA-025) move the pitch of every tuned channel, each
    ///   with a [`channel_voice::Event::ChannelPitch`].
    /// - **Master Volume and Balance** (M1 p.57) are kept in [`master`](Self::master), which you
    ///   read when you render; there is no event.
    /// - **MIDI Tuning** does what [the module docs](self) say. A dump request returns the
    ///   dump.
    /// - **Identity Request** (M1 p.40) for this device or all devices returns the Identity
    ///   Reply of [`Config::identity`], if it has one.
    ///
    /// Every other message changes nothing here. See [the type's example](Self#examples).
    pub fn receive_universal(&mut self, heard: Addressed) -> Option<Addressed> {
        self.begin();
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
                        self.changes.tuning |= changed.is_some();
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
            Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message)) => {
                self.apply_destinations(&message);
            }
            Universal::NonRealTime(universal::NonRealTime::GeneralInformation(
                general_information::Message::IdentityRequest,
            )) => {
                reply = self.identity_reply(heard.device_id);
            }
            Universal::NonRealTime(universal::NonRealTime::Dls(message)) => {
                self.apply_dls(message);
            }
            Universal::RealTime(universal::RealTime::ScalablePolyphony(table)) => {
                self.apply_mip(table);
            }
            Universal::RealTime(universal::RealTime::KeyBasedInstrumentControl(message)) => {
                self.apply_key_based(&message);
            }
            _ => {}
        }
        reply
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// use tutti_midi_set::Set;
    ///
    /// receiver.set_tuned_channels(Set::from_iter([first]));
    /// assert!(receiver.tuned_channels().contains(first));
    /// assert!(!receiver.tuned_channels().contains(second));
    /// ```
    pub fn set_tuned_channels(&mut self, channels: Set<MidiChannel>) {
        self.begin();
        self.tuned = channels;
        if self.master.tuning() != Semitones::new(0.0) {
            self.master_tuning_moved();
        }
    }

    /// Returns the channels that take key and Master Tuning.
    #[must_use]
    pub fn tuned_channels(&self) -> Set<MidiChannel> {
        self.tuned
    }

    /// Ends note `id` by a rule of your own
    /// ([`channel_voice::Receiver::release`](tutti_midi_receiver::Receiver::release)).
    ///
    /// See the example of [`end`](Self::end).
    pub fn release(&mut self, id: Id) {
        self.channel_voice.release(id);
    }

    /// Ends the sound of note `id` at once by a rule of your own
    /// ([`channel_voice::Receiver::stop`](tutti_midi_receiver::Receiver::stop)).
    pub fn stop(&mut self, id: Id) {
        self.channel_voice.stop(id);
        self.sounding.retain(|note| note.id != id);
    }

    /// Says that note `id` is fading out by a rule of your own
    /// ([`channel_voice::Receiver::stop_fading`](tutti_midi_receiver::Receiver::stop_fading)).
    ///
    /// It still follows tuning messages until [`end`](Self::end).
    ///
    /// See the example of [`end`](Self::end).
    pub fn stop_fading(&mut self, id: Id) {
        self.channel_voice.stop_fading(id);
        for note in &mut self.sounding {
            note.moved_away |= note.id == id;
        }
    }

    /// Tells of a Note Off you do not pass to [`receive`](Self::receive)
    /// ([`channel_voice::Receiver::receive_ignored_note_off`](tutti_midi_receiver::Receiver::receive_ignored_note_off)).
    ///
    /// See the example of [`ignore_note_off`](Self::ignore_note_off).
    pub fn receive_ignored_note_off(&mut self, channel: MidiChannel, key: NoteNumber) {
        self.channel_voice.receive_ignored_note_off(channel, key);
    }

    /// Forgets note `id`, whose sound is over
    /// ([`channel_voice::Receiver::end`](tutti_midi_receiver::Receiver::end)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// receiver.receive(first, ChannelVoice::note_on(key, Velocity::new(0x8000)), 1, |_| None);
    /// // Ended notes are forgotten, so they have no tuning.
    /// assert!(receiver.note_tuning(1).is_some());
    /// receiver.release(1);
    /// receiver.stop_fading(1);
    /// receiver.end(1);
    /// assert_eq!(receiver.note_tuning(1), None);
    /// ```
    pub fn end(&mut self, id: Id) {
        self.channel_voice.end(id);
        self.sounding.retain(|note| note.id != id);
    }

    /// Lets the damper pedal of `channel` catch its releasing notes again
    /// ([`channel_voice::Receiver::recapture`](tutti_midi_receiver::Receiver::recapture)).
    ///
    /// See the example of [`ignore_note_off`](Self::ignore_note_off).
    pub fn recapture(&mut self, channel: MidiChannel) {
        self.begin();
        self.channel_voice.recapture(channel);
        self.take_events();
    }

    /// Makes no Note Off end note `id` from now on
    /// ([`channel_voice::Receiver::ignore_note_off`](tutti_midi_receiver::Receiver::ignore_note_off)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// receiver.receive(first, ChannelVoice::note_on(key, Velocity::new(0x8000)), 1, |_| None);
    /// receiver.ignore_note_off(1);
    /// // The key comes up, but the note keeps sounding.
    /// receiver.receive_ignored_note_off(first, key);
    /// assert!(receiver.note_tuning(1).is_some());
    /// // No damper pedal is down, so there is nothing to catch.
    /// receiver.recapture(first);
    /// assert_eq!(receiver.next_event(), None);
    /// ```
    pub fn ignore_note_off(&mut self, id: Id) {
        self.channel_voice.ignore_note_off(id);
    }

    /// Gives `channel` its Manager Channel, as
    /// [`channel_voice::Receiver::set_manager`](tutti_midi_receiver::Receiver::set_manager) does.
    pub fn set_manager(&mut self, channel: MidiChannel, manager: Option<MidiChannel>) {
        self.begin();
        self.channel_voice.set_manager(channel, manager);
        self.take_events();
    }

    /// [`tutti_midi_receiver::Receiver::set_last_received`].
    pub fn set_last_received(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: U7,
    ) {
        self.channel_voice
            .set_last_received(channel, controller, value);
    }

    /// Gives `channel` a Pitch Bend Sensitivity that no RPN 0 of its own set, as
    /// [`channel_voice::Receiver::set_pitch_bend_sensitivity`](tutti_midi_receiver::Receiver::set_pitch_bend_sensitivity) does.
    pub fn set_pitch_bend_sensitivity(
        &mut self,
        channel: MidiChannel,
        sensitivity: PitchBendSensitivity,
    ) {
        self.begin();
        self.channel_voice
            .set_pitch_bend_sensitivity(channel, sensitivity);
        self.take_events();
    }

    /// Puts `channel` in Mono or Poly mode. A change of mode releases its notes
    /// ([`channel_voice::Receiver::set_mono`](tutti_midi_receiver::Receiver::set_mono)).
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        self.begin();
        self.channel_voice.set_mono(channel, mono);
        self.take_events();
    }

    /// Gives `channel` another start
    /// ([`channel_voice::Receiver::set_start`](tutti_midi_receiver::Receiver::set_start)).
    ///
    /// A start with another program is another instrument, so its keys lose their values.
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn set_start(&mut self, channel: MidiChannel, start: &ChannelSettings) {
        self.begin();
        let program = self.program(channel);
        self.channel_voice.set_start(channel, start);
        self.take_events();
        self.return_routed_pedal(channel);
        if self.follow_program(channel, program) {
            self.changes.keys.insert(channel);
        }
        self.apply_routing(channel);
    }

    /// Puts `channel` back to its start, and forgets what it was told
    /// ([`channel_voice::Receiver::reset_channel`](tutti_midi_receiver::Receiver::reset_channel)).
    ///
    /// This includes its tuning program and bank. A sounding note keeps its key tuning.
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn reset_channel(&mut self, channel: MidiChannel) {
        self.begin();
        let program = self.program(channel);
        self.channel_voice.reset_channel(channel);
        self.take_events();
        self.follow_program(channel, program);
        let start = *self.channel_voice.start(channel);
        self.return_position(channel, &start);
        self.apply_routing(channel);
    }

    /// Does what Reset All Controllers does to `channel`, leaving its pedals
    /// ([`channel_voice::Receiver::reset_controllers`](tutti_midi_receiver::Receiver::reset_controllers)).
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn reset_controllers(&mut self, channel: MidiChannel) {
        self.begin();
        self.channel_voice.reset_controllers(channel);
        self.take_events();
        // A routed pedal stays where it is, as its own value does.
        let pedal = self.routes[channel.index()]
            .controller()
            .is_some_and(|routed| SWITCH_CONTROLLERS.contains(&routed));
        if !pedal {
            self.reset_position(channel, ControlValue::MIN);
        }
        self.apply_routing(channel);
    }

    /// Stops every note of `channel`, fading ones too, and forgets its pedals, mode and per-note
    /// values, keeping its settings
    /// ([`channel_voice::Receiver::clear_channel`](tutti_midi_receiver::Receiver::clear_channel)).
    ///
    /// The stored tunings, the channel's Scale/Octave offsets and the Master settings stay.
    ///
    /// See the example of [`copy_channel`](Self::copy_channel).
    pub fn clear_channel(&mut self, channel: MidiChannel) {
        self.begin();
        self.sounding.retain(|note| note.channel != channel);
        self.channel_voice.clear_channel(channel);
        self.take_events();
        self.routes[channel.index()] = Route::default();
        // As a new channel: the offsets, which stay, keep what was said of them.
        self.told.channel_pressure.remove(channel);
        self.told.poly_pressure.remove(channel);
        self.told.position.remove(channel);
        // And is as a new one says it is.
        self.told.unsure_routes.remove(channel);
        self.told.unsure_positions.remove(channel);
        self.told.unsure_keys[channel.index()] = Set::EMPTY;
        self.routed_pitch[channel.index()] = RoutedPitch::NONE;
        self.clear_keys(channel);
    }

    /// Copies to channel `to` what channel `from` was told, apart from its notes
    /// ([`channel_voice::Receiver::copy_channel`](tutti_midi_receiver::Receiver::copy_channel)).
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// use tutti_ump::midi2::BendValue;
    /// // A full bend is 2 semitones with these initial values.
    /// receiver.receive(first, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// receiver.copy_channel(first, second);
    /// let notes = receiver.channel_voice_receiver();
    /// assert_eq!(notes.channel_pitch(second), notes.channel_pitch(first));
    ///
    /// receiver.set_mono(second, true);
    /// receiver.reset_controllers(second);
    /// receiver.reset_channel(second);
    /// receiver.clear_channel(second);
    /// // Nothing came as MIDI 1.0, so no registered parameter is selected.
    /// assert_eq!(receiver.selected_registered(first), None);
    /// ```
    pub fn copy_channel(&mut self, from: MidiChannel, to: MidiChannel) {
        self.begin();
        let notes = self.channel_voice.channel_notes();
        let (Some(source), Some(read)) = (notes.voice_channel(from), notes.voice_channel(to))
        else {
            return;
        };
        if source == read {
            return;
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
        self.channel_voice.copy_channel(from, to, |channel, key| {
            tunings.key_tuning(channel, key).total()
        });
        self.take_events();
        self.retune(TuningPart::Program, |note, _| note == read);
        self.routes[read.index()] = self.routes[source.index()];
        for told in [
            &mut self.told.channel_pressure,
            &mut self.told.poly_pressure,
            &mut self.told.position,
        ] {
            if told.contains(source) {
                told.insert(read);
            } else {
                told.remove(read);
            }
        }
        self.return_routed_pedal(read);
        self.copy_keys(source, read);
        self.apply_routing(read);
    }

    /// Returns the registered parameter the MIDI 1.0 input of `channel` has selected
    /// ([`channel_voice::Receiver::selected_registered`](tutti_midi_receiver::Receiver::selected_registered)).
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial);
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
    /// receiver.set_master(master);
    /// assert_eq!(core::iter::from_fn(|| receiver.next_event()).count(), 16);
    /// ```
    pub fn set_master(&mut self, master: Master) {
        self.begin();
        let before = self.master.tuning();
        self.changes.master |= master != self.master;
        self.master = master;
        if master.tuning() != before {
            self.master_tuning_moved();
        }
    }

    /// Turns off every voice of every channel
    /// ([`channel_voice::Receiver::turn_voices_off`](tutti_midi_receiver::Receiver::turn_voices_off)),
    /// and returns the pedals that came up.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi_receiver::{self as channel_voice, ChannelSettings};
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::{MidiChannel, receiver as midi1};
    /// use tutti_ump::Group;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// use tutti_universal_sysex::receiver::{Config, Receiver};
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// let channel = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// let down = ChannelVoice::control_change(ControllerNumber::SOSTENUTO, ControlValue::MAX);
    /// receiver.receive(MidiChannel::MIN, down, 1, |_| None);
    ///
    /// let lifted = receiver.turn_voices_off();
    /// assert!(lifted.sostenuto.contains(MidiChannel::MIN) && lifted.damper.is_empty());
    /// ```
    pub fn turn_voices_off(&mut self) -> LiftedPedals {
        self.begin();
        let lifted = self.channel_voice.turn_voices_off();
        self.take_events();
        lifted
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
            master_stated,
            told,
            tuned,
            equal_tempered,
            routes,
            routed,
            routed_pitch,
            keys,
            keyed,
            refused_key_values: _,
            dls,
            mip,
            app_lists: _,
            sounding: _,
            out: _,
            given: _,
            changes: _,
        } = self;
        let mut checkpoint = Checkpoint::new(self.config);
        let record = &mut *checkpoint.record;
        // The record has this receiver's room, so both copies are taken.
        let _ = channel_voice.copy_to_record(&mut record.channel_voice);
        let _ = record.keys.copy_from(keys);
        record.store = store.clone();
        record.master = *master;
        record.master_stated = *master_stated;
        record.told = *told;
        record.tuned = *tuned;
        record.equal_tempered = *equal_tempered;
        record.routes = *routes;
        record.routed = *routed;
        record.routed_pitch = *routed_pitch;
        record.keyed = *keyed;
        record.dls = *dls;
        record.follow_dls_lists();
        record.mip = *mip;
        checkpoint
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, Config::new(channel, Capacity::DEFAULT));
    /// # let (first, second) = (MidiChannel::MIN, MidiChannel::new(1).unwrap());
    /// # let key = NoteNumber::new(60).unwrap();
    /// let checkpoint = receiver.checkpoint();
    /// let parser = receiver.parser_state();
    /// # let _ = (first, key);
    /// assert!(receiver.restore(&checkpoint).is_ok());
    /// receiver.restore_parser_state(&parser);
    /// ```
    pub fn restore(&mut self, checkpoint: &Checkpoint) -> Result<(), CapacityMismatch> {
        let Receiver {
            config,
            channel_voice,
            store,
            master,
            master_stated,
            told,
            tuned,
            equal_tempered,
            routes,
            routed,
            routed_pitch,
            keys,
            keyed,
            dls,
            mip,
            ..
        } = &*checkpoint.record;
        // Every room is checked before anything changes.
        self.channel_voice.check_record(channel_voice)?;
        if self.store.capacity() != store.capacity() {
            return Err(CapacityMismatch::Tuning {
                checkpoint: store.capacity(),
                receiver: self.store.capacity(),
            });
        }
        // Takes it or changes nothing.
        if !self.keys.copy_from(keys) {
            return Err(CapacityMismatch::KeyValues {
                checkpoint: config.key_values,
                receiver: self.config.key_values,
            });
        }
        if !self.store.restore(store) {
            return Err(CapacityMismatch::Tuning {
                checkpoint: store.capacity(),
                receiver: self.store.capacity(),
            });
        }
        self.begin();
        self.channel_voice.restore_record(channel_voice)?;
        self.master = *master;
        self.master_stated = *master_stated;
        self.told = *told;
        self.tuned = *tuned;
        self.equal_tempered = *equal_tempered;
        self.routes = *routes;
        self.routed = *routed;
        self.routed_pitch = *routed_pitch;
        self.keyed = *keyed;
        self.dls = *dls;
        self.follow_dls_lists();
        self.mip = *mip;
        self.take_events();
        self.sounding.clear();
        Ok(())
    }

    /// Forgets every note, key and pedal position, and keeps everything else.
    pub fn forget_notes(&mut self) {
        self.channel_voice.forget_notes();
        self.sounding.clear();
    }

    /// Counts one more of `kind` among the
    /// [put-backs](channel_voice::Receiver::put_backs), for a layer above that reads its
    /// message.
    pub fn count_put_back(&mut self, kind: PutBack) {
        self.channel_voice.count_put_back(kind);
    }

    /// Sets the [put-backs](channel_voice::Receiver::put_backs), for a layer above that resets
    /// this receiver for a message and keeps them.
    pub fn set_put_backs(&mut self, put_backs: PutBacks) {
        self.channel_voice.set_put_backs(put_backs);
    }

    /// Puts the device back to its initial status, as General MIDI 2 asks of System On.
    ///
    /// See [the module docs](self#system-on). The notes, pedals and controllers are reset
    /// ([`channel_voice::Receiver::reset`](tutti_midi_receiver::Receiver::reset)), the Master
    /// settings go to their defaults for every ID, Scale/Octave offsets are removed and every
    /// channel plays equal temperament. The tuning programs and names
    /// ([`clear_tunings`](Self::clear_tunings) returns those), the
    /// [tuned channels](Self::tuned_channels) and [`losses`](Self::losses) stay.
    pub fn reset(&mut self) {
        self.begin();
        self.channel_voice.reset();
        self.take_events();
        self.sounding.clear();
        self.store.clear_offsets();
        self.master = Master::new();
        self.master_stated = MasterSettings::default();
        self.told = Told::default();
        self.equal_tempered = MidiChannel::all().collect();
        self.routes = [Route::default(); 16];
        self.routed_pitch = [RoutedPitch::NONE; 16];
        self.keys.clear_all();
        self.dls = Dls::Off;
        self.follow_dls_lists();
        self.mip = None;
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

    /// Puts every tuning program and name back to what [`new`](Self::new) gives: equal
    /// temperament and no name, tables your app [set](Self::set_table) or
    /// [named](Self::set_name) among them. Set those again after it.
    ///
    /// Use it with [`reset`](Self::reset), which keeps them, to rebuild a receiver from a
    /// [chase](Self::chase). The Scale/Octave offsets and the Master settings are `reset`'s.
    ///
    /// A sounding note of a channel on a program that was stored moves to equal temperament
    /// and is a [`Retune`](Event::Retune) event, and
    /// [`Changes::tuning`] says a tuning changed. It writes only the
    /// programs that were [stored](Store::is_stored), so it is cheap when few were, and does
    /// not allocate. With the default one bank all stored it takes about 3 µs on a desktop
    /// CPU. At worst, with all of 128 banks of 128 programs stored, it writes 8 MiB and
    /// takes about 100 µs.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi1::{U7, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::{Capacity, KeyTable};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = tutti_midi_receiver::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// receiver.set_table(U7::MIN, U7::MIN, KeyTable::equal_temperament())?;
    /// receiver.reset();
    /// assert!(receiver.tuning().is_stored(U7::MIN, U7::MIN));
    /// receiver.clear_tunings();
    /// assert!(!receiver.tuning().is_stored(U7::MIN, U7::MIN));
    /// # Ok::<(), tutti_universal_sysex::tuning::NoSuchTuning>(())
    /// ```
    pub fn clear_tunings(&mut self) {
        self.begin();
        let selected = selections(&self.channel_voice);
        let moving: Set<MidiChannel> = MidiChannel::all()
            .filter(|channel| {
                let (bank, program) = selected[channel.index()];
                self.store.is_stored(bank, program)
            })
            .collect();
        if self.store.clear_tunings() {
            self.changes.tuning = true;
            self.retune(TuningPart::Program, |channel, _| moving.contains(channel));
        }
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_units::{Cents, Semitones};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel = channel_voice::Config::new(notes, initial);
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
    /// since. A reset keeps what is stored, so this can differ from a new receiver's, which has
    /// none.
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

    /// Returns where a note of `key` on `channel` would sound if it started now: for a sound
    /// that is no note, such as a release sample of a key. It is the channel voice receiver's
    /// [`pitch_of_key`](channel_voice::Receiver::pitch_of_key) with the key's
    /// [tuning](Self::key_tuning), unless a pitch was given for the key (Pitch 7.25), which
    /// stands for both.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = tutti_midi_receiver::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let key = NoteNumber::new(60).unwrap();
    /// let pitch = receiver.pitch_of_key(MidiChannel::MIN, key);
    /// assert_eq!(pitch.sum(), Semitones::new(60.0));
    /// ```
    #[must_use]
    pub fn pitch_of_key(&self, channel: MidiChannel, key: NoteNumber) -> NotePitch {
        let voice = &self.channel_voice;
        let read = voice
            .channel_notes()
            .voice_channel(channel)
            .unwrap_or(channel);
        let mut pitch = voice.pitch_of_key(read, key);
        let given = PerNote::Registered(RegisteredPerNoteController::Pitch7_25);
        if !voice
            .per_note_values(read, key)
            .any(|(which, _)| which == given)
        {
            pitch.key += self.key_tuning(read, key);
        }
        pitch
    }

    /// Takes one System Common message, as the
    /// [channel voice receiver](channel_voice::Receiver::receive_system) does; read what it told
    /// from [`system`](channel_voice::Receiver::system) there. No event is given.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{U7, receiver as midi1, system::Common};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// receiver.receive_system(Common::SongSelect(U7::new(3).unwrap()));
    /// let system = receiver.channel_voice_receiver().system();
    /// assert_eq!(system.song_select, U7::new(3));
    /// ```
    pub fn receive_system(&mut self, message: Common) {
        self.channel_voice.receive_system(message);
    }

    /// Writes into `state` what a MIDI Message Report of this moment reads, as the
    /// [channel voice receiver](channel_voice::Receiver::report_state_into) does, with each
    /// routed controller where it is. It allocates nothing.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](channel_voice::CapacityMismatch) if `state` has other room than the
    /// channel voice receiver. Nothing is written.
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
    /// use tutti_midi_receiver::ReportState;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// let mut state = ReportState::new(channel_voice);
    /// receiver.report_state_into(&mut state)?;
    /// # Ok::<(), tutti_midi_receiver::CapacityMismatch>(())
    /// ```
    pub fn report_state_into(
        &self,
        state: &mut ReportState,
    ) -> Result<(), channel_voice::CapacityMismatch> {
        self.channel_voice.report_state_into(state)?;
        for channel in MidiChannel::all() {
            if let Some((controller, position)) = self.routed_position(channel) {
                let message = ChannelVoice::control_change(controller, position);
                state.record_sent(channel, message);
            }
        }
        Ok(())
    }

    /// Returns the total of what could not be kept.
    ///
    /// It counts tuning messages and selections [refused](Losses::refused) for a missing bank or
    /// program, and what the underlying receiver lost
    /// ([`channel_voice::Receiver::losses`](tutti_midi_receiver::Receiver::losses)).
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut losses = self.store.losses();
        losses += self.channel_voice.losses();
        losses += self.refused_key_values;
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

    /// The answer to an Identity Request sent to `to`.
    fn identity_reply(&self, to: Recipient) -> Option<Addressed> {
        let device = Recipient::Device(self.config.device);
        if to != Recipient::AllCall && to != device {
            return None;
        }
        let reply = general_information::Message::IdentityReply(self.config.identity?);
        Some(Addressed {
            device_id: device,
            message: Universal::NonRealTime(universal::NonRealTime::GeneralInformation(reply)),
        })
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
        self.changes.master |=
            !matches!(message, device_control::Message::GlobalParameterControl(_));
        let slot = usize::from(recipient != Recipient::AllCall);
        match message {
            device_control::Message::MasterVolume(volume) => {
                self.master.set_volume(recipient, volume);
                self.master_stated.volume[slot] = true;
            }
            device_control::Message::MasterBalance(balance) => {
                self.master.set_balance(recipient, balance);
                self.master_stated.balance[slot] = true;
            }
            device_control::Message::MasterFineTuning(fine) => {
                self.master.set_fine_tuning(fine);
                self.master_stated.fine = true;
                self.master_tuning_moved();
            }
            device_control::Message::MasterCoarseTuning(coarse) => {
                self.master.set_coarse_tuning(coarse);
                self.master_stated.coarse = true;
                self.master_tuning_moved();
            }
            // CA-024's effect parameters are the instrument's effects'.
            device_control::Message::GlobalParameterControl(_) => {}
        }
    }

    fn master_tuning_moved(&mut self) {
        self.channel_voice
            .set_master_tuning(self.master.tuning(), self.tuned);
        self.take_events();
    }

    /// A store into program 0 of bank 0 ends the equal temperament a reset gave the channels on
    /// it. `changes` are a Single Note Tuning Change's: one that names no frequency stores
    /// nothing.
    fn end_equal_temperament_after_store(
        &mut self,
        changed: Option<Changed>,
        changes: Option<&KeyChanges>,
    ) {
        if let Some(Changed::Channels(channels)) = changed {
            self.told.scale_octave = self.told.scale_octave.union(channels);
        }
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
        self.changes.tuning |= changed.is_some();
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
                // A note the channel voice receiver no longer keeps the pitch of is its
                // key's. One it was told a pitch for stays at it.
                self.channel_voice.retune(note.id, tuning);
                let key = self.channel_voice.note_pitch(note.id).map_or_else(
                    || Semitones::new(f64::from(note.key.get()) + tuning.get()),
                    |pitch| pitch.key,
                );
                self.out.push(Event::Retune { id: note.id, key });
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
fn selections<Id: Copy + Eq + core::hash::Hash>(
    channel_voice: &channel_voice::Receiver<Id>,
) -> [(U7, U7); 16] {
    let mut selected = [(U7::MIN, U7::MIN); 16];
    for channel in MidiChannel::all() {
        let state = channel_voice.channel(channel);
        selected[channel.index()] = (state.tuning_bank(), state.tuning_program());
    }
    selected
}

/// Keeps the tuning of the notes a note event leaves with a sound.
fn track<Id: Copy + Eq + core::hash::Hash, V: Copy, R: Copy>(
    sounding: &mut Vec<Sounding<Id>>,
    tunings: Tunings<'_>,
    event: midi1::Event<Id, V, R>,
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
