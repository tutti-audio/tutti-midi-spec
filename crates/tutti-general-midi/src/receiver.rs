//! A General MIDI 2 receiver of the notes of one Group's channels (RP-024 with RP-036, RP-037
//! and RP-045): the Melody and Rhythm Channels, the modes and the GM System messages.
//!
//! [`Receiver`] is a layer over [`tutti_universal_sysex::receiver::Receiver`]
//! ([`universal_receiver`](Receiver::universal_receiver)), which decides which notes sound,
//! reads each channel's messages and applies the tuning. This one adds General MIDI's rules:
//!
//! - which channels are Rhythm Channels, and what Bank Select does to that
//!   ([`role`](Receiver::role)), and the bank and program each Channel plays
//!   ([`program`](Receiver::program));
//! - what a Rhythm Channel does not respond to;
//! - the status GM1 System On, GM2 System On and GM System Off leave the device in;
//! - the Reverb's and Chorus's parameters ([`reverb`](Receiver::reverb),
//!   [`chorus`](Receiver::chorus));
//! - what Controller Destination Setting routes each Channel's controllers to
//!   ([`controller_destinations`](Receiver::controller_destinations));
//! - Active Sensing: [`turn_voices_off`](Receiver::turn_voices_off) on a timeout (section
//!   5.1);
//! - what Key-Based Instrument Control sets of each key
//!   ([`key_controls`](Receiver::key_controls), [`key_pan`](Receiver::key_pan)).
//!
//! Give it a Group's Channel Voice messages ([`receive`](Receiver::receive), with MIDI 1.0 ones
//! through [`translate`](Receiver::translate)) and the Universal messages a
//! [`universal::Reader`] returns for the device
//! ([`receive_universal`](Receiver::receive_universal)). It owns no voice, starts no thread,
//! takes no time and never waits.
//!
//! # Melody and Rhythm Channels
//!
//! A Channel starts as the [`InitializedMode`] says, in General MIDI 2 with Channel 10 alone a
//! Rhythm Channel (sections 2.4 and 3.3.1). On a [switchable
//! channel](Config::switchable_channels), by default 10 and 11, a Program Change with Bank
//! 78H/xxH makes it a Rhythm Channel and one with Bank 79H/xxH a Melody Channel (section
//! 3.3.1); an [`Event::Role`] says so. The Bank Select changes nothing until the Program Change.
//! Neither releases or mutes a note, and neither resets a controller (sections 3.2 and 3.3.1).
//!
//! # A Rhythm Channel
//!
//! - **Note Off** is ignored, but for note 88 of the Orchestra Set and notes 47 to 84 of the SFX
//!   Set ([`percussion`], section 2.8.1), decided by the Drum Set the Channel
//!   has when the note is struck. A note that takes none goes on until the caller
//!   [ends](Receiver::end) it, or an all-off message releases or stops it.
//! - **It stays polyphonic** (Mode 4 is a Melody Channel's, section 2.5): a Mono Mode On with
//!   M of 1 is its All Notes Off alone (section 3.5.6), and the Legato Footswitch does nothing.
//! - **Exclusive percussion**: a Note On mutes at once every sounding note of the Channel
//!   that is in the key's group of the Drum Set the Channel has, an [`Event::Universal`] of a
//!   note's [`Stop`](midi1::Event::Stop) before the new note starts
//!   ([`percussion::exclusive_group`], section 2.8.1). A sounding note keeps the group it was
//!   struck in, so after a change of Drum Set it is muted by a note of the same group alone.
//! - **No tuning moves its keys**: no key or Scale/Octave tuning and no Master Tuning
//!   (CA-025; General MIDI 2 sections 4.2, 4.3 and 4.7).
//! - With [`Config::recommended_ignores`], on by default, it also does not respond to what
//!   General MIDI 2 recommends: Modulation Depth, Portamento On/Off, the damper, Sostenuto,
//!   RPN 0, 1, 2 and 5, Pitch Bend and Channel Pressure (sections 3.3, 3.4, 3.6 and 3.7). A
//!   pedal or switch still takes the value that lifts it, so none put down while the Channel
//!   was a Melody Channel stays down.
//!
//! Its Channel Volume, Expression and Pan are the kit's (sections 3.3.4 to 3.3.6).
//!
//! # The instrument's
//!
//! The Soft pedal (CC 67, section 3.3.10) is kept as a position, on from 64 and off at first
//! ([`midi1::Receiver::is_soft_down`](tutti_midi1::receiver::Receiver::is_soft_down)); how a new
//! note sounds softer is the instrument's. Reset All Controllers and System On lift it, and a
//! Rhythm Channel does not respond to it.
//!
//! The Sound Controllers (CC 71 to 78, sections 3.3.11 to 3.3.18) are each Channel's
//! [`sound_controller`](tutti_ump::controller_state::ControllerState::sound_controller), no
//! change at first; how each changes a sound is the instrument's. Reset All Controllers leaves
//! them (RP-015), System On returns them to no change, and a Rhythm Channel does not respond to
//! them.
//!
//! The Reverb and Chorus Send Levels (CC 91 and 93) are each Channel's too, 40 and 0 at first;
//! [`effect_send::level`](crate::effect_send::level) gives the amplitude of one (sections
//! 3.3.19 and 3.3.20). Reset All Controllers leaves them.
//!
//! Global Parameter Control sets the Reverb's and the Chorus's parameters (sections 4.4 and
//! 4.5), Large Hall and Chorus 3 at first and again after System On; how they sound is the
//! instrument's. It is a parameter at a time: a pair the specification does not define is
//! ignored (CA-024). The specification asks that it be used where no sound plays, which this
//! receiver does not check.
//!
//! # Controller Destination Setting
//!
//! A message routes a Channel's Channel Pressure, or one of its Control Changes, to the
//! parameters and ranges of section 4.6
//! ([`controller_destination_setting`](crate::controller_destination_setting)). Each replaces
//! what its source did, and a Control Change's replaces any other controller's; one for
//! Polyphonic Key Pressure, which General MIDI 2 does not require, is ignored, as is every
//! one for a Rhythm Channel. System On returns the Channels to no routing.
//! [`controller_destinations`](Receiver::controller_destinations) says what a Channel has,
//! with where its controller is.
//!
//! **A routed Control Change does only what its message says** (section 4.6.2: "it will now
//! only control what the most recent Controller Destination Setting message specifies"). Its
//! position is kept, and it no longer does its own job: a routed Channel Volume leaves the
//! volume where it was, a routed damper keeps no note. The same holds for the LSB (CC 33 to
//! 63) of a routed CC 1 to 31, which is half of that controller's value, and for a message with
//! no destinations, after which the controller does nothing. A pedal or switch at a value that
//! lifts it is still lifted, so none put down before the message stays down.
//!
//! A message for another Control Change returns the one routed before to its default (section
//! 4.6.2): the value a Channel starts with, applied to its own job again, so a pedal is lifted
//! and Channel Volume is 100. Channel Pressure's routing is left as it is. Reset All
//! Controllers keeps the routings (section 3.5.2 lists no setting).
//!
//! **Pitch Control is applied here**: what Channel Pressure and the controller add, each its
//! range times its position, is the Channel's
//! [Pitch Control](channel_voice::Receiver::pitch_control), part of every note's pitch. The
//! specification gives no law between 0 and the full value; this one is linear. Filter Cutoff,
//! Amplitude and the LFO depths are the instrument's.
//!
//! # Key-Based Instrument Control
//!
//! A message sets the Volume, Pan, Reverb Send and Chorus Send of one key of one Channel
//! (section 4.8), kept until the Channel gets another Drum Set, changes between Melody and
//! Rhythm, or System On. A Melody Channel does not respond to it, as section 4.8 recommends.
//! [`key_pan`](Receiver::key_pan) is the Pan the key has, its preset of Appendix B until a
//! message gives one.
//!
//! It does not respond to the Controller
//! Destination Setting either (section 4.6), and the Key-Based Instrument Controllers are the
//! Rhythm Channels' alone (section 4.8).
//!
//! # GM System messages
//!
//! GM1 System On and GM2 System On (sections 4.9.1 and 4.9.2) put the device in General MIDI's
//! initial status: no note, every Channel in Mode 3 (section 2.5) with
//! [`INITIAL_VALUES`], equal temperament, Channel 10 the Rhythm Channel with the Standard Set,
//! and the Master settings the All Call ID sets back at their defaults (the device's own stay,
//! M1 p.57). GM System Off (section 4.9.3) returns it to the [`InitializedMode`]; a device with
//! none is exclusively General MIDI and ignores it.
//!
//! Each is reported as one [`Event::Reset`]: the caller mutes every sound it has, the tails of
//! released notes too, without a click, and is done within
//! [`RESET_DEADLINE`](crate::system_message::RESET_DEADLINE). The receiver's own state is reset
//! when the call returns.
//!
//! # Capacity
//!
//! [`Receiver::new`] sizes it, and nothing allocates after that. It keeps at least
//! [`POLYPHONY`] notes (section 2.2), and [`Config::notes`] where that is
//! more.
//!
//! ```
//! use core::num::NonZeroUsize;
//! use tutti_general_midi::channel::Role;
//! use tutti_general_midi::receiver::{Config, Event, Receiver};
//! use tutti_midi1::channel_voice::NoteNumber;
//! use tutti_midi1::{MidiChannel, U7};
//! use tutti_ump::Group;
//! use tutti_ump::midi2::{Bank, ChannelVoice};
//! use tutti_units::Semitones;
//! use tutti_universal_sysex::tuning::Capacity;
//!
//! let config = Config::new(
//!     NonZeroUsize::new(64).unwrap(),
//!     Semitones::new(48.0),
//!     Capacity::DEFAULT,
//! );
//! let mut receiver = Receiver::<u32>::new(Group::MIN, config);
//! let eleven = MidiChannel::new(10).unwrap();
//! assert_eq!(receiver.role(eleven), Role::Melody);
//! let program = ChannelVoice::ProgramChange {
//!     program: U7::MIN,
//!     bank: Some(Bank { msb: U7::new(0x78).unwrap(), lsb: U7::MIN }),
//! };
//! let received = receiver.receive(eleven, program, 1, |_| None);
//! assert_eq!(received.events, [Event::Role { channel: eleven, role: Role::Rhythm }]);
//! ```

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::num::NonZeroUsize;

use tutti_midi_set::Set;
use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::data_types::U28;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver::{self as midi1, BasicChannels, Overlap};
use tutti_midi1::reset_all_controllers;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::controller_state::{ControllerState, InitialValues};
use tutti_ump::midi2::{Bank, ChannelVoice, ControlValue};
use tutti_ump::receiver::{self as channel_voice, NoteData, ParserState};
use tutti_ump::{Address, Group, Message, Ump, sysex7};
use tutti_units::{Losses, Normalized, RoundFrom, Semitones};
use tutti_universal_sysex::controller_destination_setting::{self, ControlSource};
use tutti_universal_sysex::device_control;
use tutti_universal_sysex::device_control::global_parameter_control::{
    self, Parameter, ParameterIdWidth, ValueWidth,
};
use tutti_universal_sysex::device_control::master::Master;
use tutti_universal_sysex::gm;
use tutti_universal_sysex::key_based_instrument_control;
use tutti_universal_sysex::receiver as universal_receiver;
use tutti_universal_sysex::tuning::{Capacity, KeyTable, Name, NoSuchTuning};
use tutti_universal_sysex::{Addressed, DeviceId, Recipient, Universal, universal};

use crate::channel::{PERCUSSION_BANK, Role, SOUND_SET_BANK};
use crate::controller_destination_setting::{ControlChange, Ranges, Routing};
use crate::key_based_instrument_control::Controls;
use crate::percussion::ExclusiveGroup;
use crate::system_message::Status;
use crate::{INITIAL_VALUES, POLYPHONY, chorus, master, percussion, reverb, slot_path};

mod pieces;
mod touched;
mod tuning;

pub use pieces::{Piece, Pieces};
use touched::MasterSettings;
pub use touched::Touched;

/// The number of MIDI Channels (section 2.3).
const CHANNELS: usize = 16;

/// [`crate::channel::DEFAULT_RHYTHM_CHANNEL`] alone, as the bit of its number.
const CHANNEL_10: Set<MidiChannel> = Set::from_bits(0b0000_0010_0000_0000).unwrap();

/// [`crate::channel::DEFAULT_RHYTHM_CHANNEL`] and [`crate::channel::SECOND_RHYTHM_CHANNEL`].
const CHANNELS_10_AND_11: Set<MidiChannel> = Set::from_bits(0b0000_0110_0000_0000).unwrap();

/// The mode a device starts in and GM System Off returns it to (section 4.9.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InitializedMode {
    /// What each Channel's controllers start with.
    pub initial_values: InitialValues,
    /// Whether each Channel starts in Mono (Mode 4).
    pub mono: bool,
    /// The Rhythm Channels it starts with. They start in Poly whatever `mono` says.
    pub rhythm_channels: Set<MidiChannel>,
}

impl InitializedMode {
    /// General MIDI 2's initial status: [`INITIAL_VALUES`], Mode 3 and Channel 10 the Rhythm
    /// Channel (sections 2.4, 2.5 and 3). What an exclusively General MIDI device starts in.
    #[must_use]
    pub const fn general_midi_2() -> Self {
        Self {
            initial_values: INITIAL_VALUES,
            mono: false,
            rhythm_channels: CHANNEL_10,
        }
    }
}

/// What a [`Receiver`] is built with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// The most notes it keeps, those whose key is down and those that sound; raised to
    /// [`POLYPHONY`] when less.
    pub notes: NonZeroUsize,
    /// What a Mono Channel does with an overlapped note.
    pub mono_overlap: Overlap,
    /// Whether CC 66 keeps notes. General MIDI 2 requires it (section 3.3.9).
    pub sostenuto: bool,
    /// Whether the damper pressed after a Note Off takes the releasing note again, an
    /// [`midi1::Event::Recapture`]. General MIDI 2 requires it of pianos and related timbres
    /// (section 3.3.7): the caller applies it to those, and to a note whose level is above its
    /// sustain level.
    pub redamper: bool,
    /// The Channels a Program Change with Bank 78H or 79H switches between Rhythm and Melody:
    /// 10 and 11 (section 3.3.1). Any other may be added (section 2.4, optional).
    pub switchable_channels: Set<MidiChannel>,
    /// Whether Rhythm Channels also do not respond to what General MIDI 2 recommends they not
    /// (see [the module docs](self)).
    pub recommended_ignores: bool,
    /// The device's mode apart from General MIDI, or `None` for a device that is exclusively
    /// General MIDI, which starts in [`InitializedMode::general_midi_2`] and ignores GM System
    /// Off (section 4.9.3).
    pub initialized_mode: Option<InitializedMode>,
    /// How far a full Per-Note Pitch Bend reaches until RPN 00/07 says otherwise.
    pub per_note_bend_range: Semitones,
    /// How many tuning banks, and programs a bank, it stores.
    pub tuning: Capacity,
    /// The device's own ID, which its replies carry.
    pub device: DeviceId,
}

impl Config {
    /// An exclusively General MIDI 2 device with room for `notes` notes: legato on overlap,
    /// Sostenuto, re-damper, Channels 10 and 11 switchable, the recommended ignores, and the
    /// device [`DeviceId::DEFAULT`].
    #[must_use]
    pub const fn new(
        notes: NonZeroUsize,
        per_note_bend_range: Semitones,
        tuning: Capacity,
    ) -> Self {
        Self {
            notes,
            mono_overlap: Overlap::Legato,
            sostenuto: true,
            redamper: true,
            switchable_channels: CHANNELS_10_AND_11,
            recommended_ignores: true,
            initialized_mode: None,
            per_note_bend_range,
            tuning,
            device: DeviceId::DEFAULT,
        }
    }

    /// This configuration with `mono_overlap`.
    #[must_use]
    pub const fn with_mono_overlap(mut self, mono_overlap: Overlap) -> Self {
        self.mono_overlap = mono_overlap;
        self
    }

    /// This configuration with CC 66 keeping notes, or not.
    #[must_use]
    pub const fn with_sostenuto(mut self, sostenuto: bool) -> Self {
        self.sostenuto = sostenuto;
        self
    }

    /// This configuration with re-damper, or without.
    #[must_use]
    pub const fn with_redamper(mut self, redamper: bool) -> Self {
        self.redamper = redamper;
        self
    }

    /// This configuration with `channels` switchable by Bank Select.
    #[must_use]
    pub const fn with_switchable_channels(mut self, channels: Set<MidiChannel>) -> Self {
        self.switchable_channels = channels;
        self
    }

    /// This configuration with the recommended ignores, or without.
    #[must_use]
    pub const fn with_recommended_ignores(mut self, ignores: bool) -> Self {
        self.recommended_ignores = ignores;
        self
    }

    /// This configuration for a device with the initialized mode `mode`.
    #[must_use]
    pub const fn with_initialized_mode(mut self, mode: InitializedMode) -> Self {
        self.initialized_mode = Some(mode);
        self
    }

    /// This configuration for the device `device`.
    #[must_use]
    pub const fn with_device(mut self, device: DeviceId) -> Self {
        self.device = device;
        self
    }

    /// The most events one call of a [`Receiver`] built with this reports: the universal
    /// receiver's ([`universal_receiver::Config::max_events`]), or, were it ever more, a role
    /// and a pitch for every Channel, and one pitch more for a Pitch Control. A caller that copies the events out can size its buffer
    /// with it.
    #[must_use]
    pub const fn max_events(&self) -> usize {
        // The bound is the capacity's, not the mode's.
        let under = self.universal_config(INITIAL_VALUES, false).max_events();
        // One more for a Pitch Control that moved.
        if under > CHANNELS + 1 {
            under + 1
        } else {
            CHANNELS + 2
        }
    }

    fn mode(&self) -> InitializedMode {
        self.initialized_mode
            .unwrap_or_else(InitializedMode::general_midi_2)
    }

    /// [`notes`](Self::notes), raised to [`POLYPHONY`].
    pub(crate) const fn kept_notes(&self) -> NonZeroUsize {
        match NonZeroUsize::new(POLYPHONY) {
            Some(least) if least.get() > self.notes.get() => least,
            _ => self.notes,
        }
    }

    /// The universal receiver's configuration for a mode of `initial_values` and `mono`.
    const fn universal_config(
        &self,
        initial_values: InitialValues,
        mono: bool,
    ) -> universal_receiver::Config {
        let channel_notes = midi1::Config::new(self.kept_notes())
            .with_basic_channels(BasicChannels::Each { mono })
            .with_mono_overlap(self.mono_overlap)
            .with_sostenuto(self.sostenuto);
        let channel_voice =
            channel_voice::Config::new(channel_notes, initial_values, self.per_note_bend_range);
        universal_receiver::Config::new(channel_voice, self.tuning).with_device(self.device)
    }
}

/// What the caller is to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// What the universal receiver says: start, move, release, retune or stop a note.
    Universal(universal_receiver::Event<Id>),
    /// `channel` is now a `role` Channel: its Program Changes select from that role's sound
    /// set.
    Role {
        /// The Channel.
        channel: MidiChannel,
        /// Its role.
        role: Role,
    },
    /// A GM System message, or an MPE receiver's System Reset, reset the device to `0`: mute every sound, tails too, without a
    /// click, within [`RESET_DEADLINE`](crate::system_message::RESET_DEADLINE). Every note,
    /// pedal and controller is forgotten here, so every channel's pitch and level is to be read
    /// again.
    Reset(Status),
}

/// What a message did.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Received<'a, Id> {
    /// The strike a Note On started or a Note Off ended, or `None` when the message was for no
    /// note.
    pub note: Option<Id>,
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

/// What a Channel plays: a program of a bank, on a Rhythm Channel a Drum Set
/// ([`Receiver::program`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Program {
    /// The bank: the MSB of the Channel's role, 79H ([`SOUND_SET_BANK`]) or 78H
    /// ([`PERCUSSION_BANK`]), and the LSB of the last Bank Select taken.
    pub bank: Bank,
    /// The program number, from 0.
    pub number: U7,
}

/// The program number and Bank Select LSB a Channel keeps; the bank's MSB is its role's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Selected {
    number: U7,
    bank_lsb: U7,
}

impl Selected {
    const INITIAL: Self = Self {
        number: U7::MIN,
        bank_lsb: U7::MIN,
    };
}

/// The most SysEx7 packets of the effects' messages: three for the Reverb's 13 bytes and four
/// for the Chorus's 19.
const EFFECT_PACKETS: usize = 7;
/// The SysEx7 packets of the Master settings: Volume and Balance for each of the two IDs, and
/// Fine and Coarse Tuning, one each.
const MASTER_PACKETS: usize = 6;

/// The most SysEx7 packets of a Channel's two routings: three for each message's 17 or 18
/// bytes.
const ROUTE_PACKETS: usize = 6;

/// The number of keys.
const KEYS: usize = 128;

/// What is set of each key of one Channel.
type Keys = [Controls; KEYS];

/// The most SysEx7 packets of a key's message: three for its 14 bytes.
const KEY_PACKETS: usize = 3;

/// The controllers Controller Destination Setting can route (CA-022: 01H to 1FH and 40H to
/// 5FH) are all below this one.
const ROUTABLE: u8 = 0x60;

/// Where each controller below [`ROUTABLE`] of one Channel is.
type Positions = [ControlValue; ROUTABLE as usize];

/// The controllers whose position a chase never writes: those this layer reads from the
/// [`ControllerState`], Sostenuto, which the
/// channel notes' chase tells, and Portamento Control, which is a note's source and no
/// position.
const fn is_chased_elsewhere(controller: u8) -> bool {
    matches!(
        controller,
        1 | 5 | 7 | 10 | 11 | 66 | 70..=79 | 84 | 91 | 93
    )
}

/// Whether `controller` is a pedal or switch, on from 64 (CC 64 to 69).
const fn is_switch(controller: ControllerNumber) -> bool {
    matches!(controller.get(), 64..=69)
}

/// Each controller's position on a Channel nothing was told, given its `initial` values.
fn initial_positions(initial: InitialValues) -> Positions {
    let mut positions = [ControlValue::MIN; ROUTABLE as usize];
    for (controller, position) in positions.iter_mut().enumerate() {
        *position = match controller {
            7 => initial.volume.into(),
            // Balance: 64 is equal balance (MIDI 1.0 Detailed Specification p.13).
            8 => ControlValue::CENTER,
            10 => initial.pan.into(),
            11 => initial.expression.into(),
            70..=79 => ControlValue::CENTER,
            91 => initial.reverb_send.into(),
            93 => initial.chorus_send.into(),
            _ => ControlValue::MIN,
        };
    }
    positions
}

/// What a Controller Destination Setting gave a Channel.
#[derive(Clone, Copy, Debug, Default)]
struct Route {
    channel_pressure: Ranges,
    control_change: Option<(controller_destination_setting::ControllerNumber, Ranges)>,
}

/// What a [`Receiver`] has been told that outlives its notes, as
/// [`checkpoint`](Receiver::checkpoint) takes it: the universal receiver's
/// [`Checkpoint`](universal_receiver::Checkpoint), the device's status, each Channel's role,
/// program and Bank Select, Controller Destination Settings, routable controllers' positions
/// and Key-Based Instrument Controls, and the Reverb and Chorus. Its size is fixed by the
/// receiver's tuning capacity; it holds the keys' controls on the heap and is not `Copy`.
#[derive(Clone, Debug)]
pub struct Checkpoint {
    universal: universal_receiver::Checkpoint,
    status: Status,
    rhythm: Set<MidiChannel>,
    programs: [Selected; CHANNELS],
    reverb: reverb::Parameters,
    chorus: chorus::Parameters,
    routes: [Route; CHANNELS],
    /// One for each Channel.
    positions: Box<[Positions]>,
    /// One for each Channel.
    keys: Box<[Keys]>,
}

/// The receiver, over the caller's note id `Id`. See the module docs.
#[derive(Debug)]
pub struct Receiver<Id> {
    group: Group,
    config: Config,
    /// What the last GM System message, or [`reset`](Self::reset), put the device in.
    status: Status,
    universal: universal_receiver::Receiver<Id>,
    rhythm: Set<MidiChannel>,
    programs: [Selected; CHANNELS],
    reverb: reverb::Parameters,
    chorus: chorus::Parameters,
    routes: [Route; CHANNELS],
    /// One for each Channel.
    positions: Vec<Positions>,
    /// One for each Channel.
    keys: Vec<Keys>,
    /// The notes struck in an exclusive group, each with the group, at most one for each note
    /// kept. One whose sound is over stays until its place or its id is wanted.
    grouped: Vec<(Id, ExclusiveGroup)>,
    out: Vec<Event<Id>>,
}

impl<Id: Copy + Eq> Clone for Receiver<Id> {
    /// A copy with the original's room: a derived clone would shrink it, and a message would
    /// then allocate.
    fn clone(&self) -> Self {
        let mut grouped = Vec::with_capacity(self.grouped.capacity());
        grouped.extend_from_slice(&self.grouped);
        Self {
            group: self.group,
            config: self.config,
            status: self.status,
            universal: self.universal.clone(),
            rhythm: self.rhythm,
            programs: self.programs,
            reverb: self.reverb,
            chorus: self.chorus,
            routes: self.routes,
            positions: self.positions.clone(),
            keys: self.keys.clone(),
            grouped,
            out: Vec::with_capacity(self.out.capacity()),
        }
    }
}

impl<Id: Copy + Eq> Receiver<Id> {
    /// The most packets [`chase`](Self::chase) writes of a receiver with room for `tuning`: the
    /// channel voice receiver's, a tuning dump of every program, the sixteen Scale/Octave
    /// Tuning messages there can be, two
    /// Program Changes for each Channel, the one SysEx7 packet of a GM System message, the
    /// seven of the Reverb's and Chorus's Global Parameter Control messages, the six of the
    /// Master settings and, for each
    /// Channel, those of two Controller Destination Settings, the positions of the
    /// controllers one could route and a Key-Based Instrument Control of every key.
    #[must_use]
    pub const fn chase_messages(tuning: Capacity) -> usize {
        channel_voice::Receiver::<u8>::CHASE_MESSAGES
            + tuning::programs(tuning) * tuning::DUMP_PACKETS
            + CHANNELS * tuning::OCTAVE_PACKETS
            + 2 * CHANNELS
            + 1
            + EFFECT_PACKETS
            + MASTER_PACKETS
            + CHANNELS * (ROUTE_PACKETS + ROUTABLE as usize + KEYS * KEY_PACKETS)
    }

    /// A receiver of `group`'s channels built with `config`, in its initialized mode.
    /// Allocates; nothing else does.
    #[must_use]
    pub fn new(group: Group, config: Config) -> Self {
        let mode = config.mode();
        let universal = config.universal_config(mode.initial_values, mode.mono);
        let mut receiver = Self {
            group,
            config,
            status: Status::Initialized,
            universal: universal_receiver::Receiver::new(group, universal),
            rhythm: Set::EMPTY,
            programs: [Selected::INITIAL; CHANNELS],
            reverb: reverb::Parameters::default(),
            chorus: chorus::Parameters::default(),
            routes: [Route::default(); CHANNELS],
            positions: alloc::vec![initial_positions(mode.initial_values); CHANNELS],
            keys: alloc::vec![[Controls::PRESET; KEYS]; CHANNELS],
            grouped: Vec::with_capacity(config.kept_notes().get()),
            out: Vec::with_capacity(config.max_events()),
        };
        receiver.enter(Status::Initialized);
        receiver
    }

    /// Returns what it was built with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
    }

    /// Reads a MIDI 1.0 Channel Voice message of `channel` as MIDI 2.0, for
    /// [`receive`](Self::receive)
    /// ([`channel_voice::Receiver::translate`](tutti_ump::receiver::Receiver::translate)): a
    /// Bank Select comes with the next Program Change. A Control Change the Channel routes is
    /// read as itself, a Data Entry too.
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        // A routed Data Entry or High Resolution Velocity Prefix is no part of a sequence.
        if let midi1_voice::Message::ControlChange { controller, value } = message
            && self.is_routed(channel, controller)
        {
            return Some(ChannelVoice::control_change(controller, value.into()));
        }
        self.universal.translate(channel, message)
    }

    /// Reads one Channel Voice message of `channel`, a Note On as the strike `id`, as
    /// [`universal_receiver::Receiver::receive`] does, by General MIDI's rules (see [the
    /// module docs](self)).
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Received<'_, Id> {
        self.out.clear();
        let rhythm = self.rhythm.contains(channel);
        let message = if rhythm {
            self.filter_for_rhythm_channel(channel, message)
        } else {
            Some(message)
        };
        let Some(message) = message else {
            return Received {
                note: None,
                events: &self.out,
            };
        };
        if let ChannelVoice::ProgramChange { program, bank } = message {
            self.program_change(channel, program, bank);
        }
        if let ChannelVoice::ControlChange { controller, value } = message {
            self.track_controller_position(channel, controller, value);
            // Section 4.6.2: it controls its destinations alone. A switch going off still lifts
            // what it put down before it was routed.
            let lifts = is_switch(controller) && !value.to_u7().is_on();
            if self.is_routed(channel, controller) && !lifts {
                self.apply_pitch_control(channel);
                return Received {
                    note: None,
                    events: &self.out,
                };
            }
        }
        let notes = self.universal.channel_voice_receiver().channel_notes();
        let was_down = notes.is_damper_down(channel);
        let received = self.universal.receive(channel, message, id, choose);
        let note = received.note;
        self.out
            .extend(received.events.iter().map(|&event| Event::Universal(event)));
        if matches!(message, ChannelVoice::NoteOn { .. }) && note.is_some() {
            // The id is the new strike's from here on.
            self.grouped.retain(|&(old, _)| old != id);
        }
        match message {
            ChannelVoice::NoteOn { note: key, .. } if rhythm && note.is_some() => {
                let drum_set = self.programs[channel.index()].number;
                if !percussion::takes_note_off(drum_set, key) {
                    self.universal.ignore_note_off(id);
                }
                if let Some(group) = percussion::exclusive_group(drum_set, key) {
                    self.mute_group(channel, group, id);
                }
            }
            // A Note Off that ended no note has come all the same (M2-104 section 7.4.5).
            ChannelVoice::NoteOff { note: key, .. } if rhythm && note.is_none() => {
                self.universal.receive_ignored_note_off(channel, key);
            }
            ChannelVoice::ControlChange {
                controller: ControllerNumber::DAMPER_PEDAL,
                value,
            } if self.config.redamper && !was_down && value.to_u7().is_on() => {
                let events = self.universal.recapture(channel);
                self.out
                    .extend(events.iter().map(|&event| Event::Universal(event)));
            }
            _ => {}
        }
        self.apply_pitch_control(channel);
        Received {
            note,
            events: &self.out,
        }
    }

    /// Keeps where `controller` of `channel` is, and on Reset All Controllers returns those it
    /// sets.
    fn track_controller_position(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: ControlValue,
    ) {
        let positions = &mut self.positions[channel.index()];
        if controller == ControllerNumber::RESET_ALL_CONTROLLERS {
            for reset in reset_all_controllers::SET {
                if let (Some(position), Some(value)) = (
                    positions.get_mut(usize::from(reset.get())),
                    reset_all_controllers::controller_value(reset),
                ) {
                    *position = value.into();
                }
            }
        } else if let Some(position) = positions.get_mut(usize::from(controller.get())) {
            *position = value;
        }
    }

    /// Whether `channel` responds to Controller Destination Setting (section 4.6).
    fn is_routable(&self, channel: MidiChannel) -> bool {
        !(self.config.recommended_ignores && self.rhythm.contains(channel))
    }

    /// Whether `controller` is the Control Change that `channel` routes, or its LSB.
    pub(crate) fn is_routed(&self, channel: MidiChannel, controller: ControllerNumber) -> bool {
        self.is_routable(channel)
            && self.routes[channel.index()]
                .control_change
                .and_then(|(routed, _)| ControllerNumber::new(routed.get()))
                .is_some_and(|routed| controller == routed || routed.lsb() == Some(controller))
    }

    /// Returns `controller` of `channel`, which a message for another has just replaced, to its
    /// default (section 4.6.2: "that controller will be reset to its default").
    fn reset_to_default(&mut self, channel: MidiChannel, controller: ControllerNumber) {
        let defaults = initial_positions(self.mode_of(self.status).initial_values);
        let positions = &mut self.positions[channel.index()];
        for number in [Some(controller), controller.lsb()].into_iter().flatten() {
            let index = usize::from(number.get());
            if let (Some(position), Some(&default)) =
                (positions.get_mut(index), defaults.get(index))
            {
                *position = default;
            }
        }
        let initial = self.mode_of(self.status).initial_values;
        let events = self
            .universal
            .reset_controller(channel, controller, initial);
        self.out
            .extend(events.iter().map(|&event| Event::Universal(event)));
    }

    /// What `channel`'s routings add to its pitch with Channel Pressure at `pressure`, 0 to 1,
    /// and the routed controller at `position`, or where the Channel has it.
    pub(crate) fn pitch_control_at(
        &self,
        channel: MidiChannel,
        pressure: f64,
        position: Option<ControlValue>,
    ) -> Semitones {
        let routing = self.controller_destinations(channel);
        let mut pitch = routing.channel_pressure.pitch_offset() * pressure;
        if let Some(routed) = routing.control_change {
            let position = Normalized::round_from(position.unwrap_or(routed.position));
            pitch += routed.ranges.pitch_offset() * position.get();
        }
        pitch
    }

    /// Gives the universal receiver what `channel`'s routings add to its pitch now, and says
    /// the channel's pitch when that moved.
    fn apply_pitch_control(&mut self, channel: MidiChannel) {
        let lower = self.universal.channel_voice_receiver();
        let pressure = lower.channel(channel).pressure();
        let pitch = self.pitch_control_at(channel, pressure.get(), None);
        if pitch != lower.pitch_control(channel) {
            let events = self.universal.set_pitch_control(channel, pitch);
            self.out
                .extend(events.iter().map(|&event| Event::Universal(event)));
        }
    }

    /// Whether `channel` responds to Key-Based Instrument Control (section 4.8).
    fn is_keyed(&self, channel: MidiChannel) -> bool {
        !self.config.recommended_ignores || self.rhythm.contains(channel)
    }

    /// Takes a Key-Based Instrument Control (section 4.8).
    fn apply_key_based_control(&mut self, message: &key_based_instrument_control::Message) {
        if self.is_keyed(message.channel) {
            let keys = &mut self.keys[message.channel.index()];
            let controls = &mut keys[usize::from(message.key.get())];
            message
                .controls()
                .iter()
                .for_each(|&control| controls.set(control));
        }
    }

    /// Takes a Controller Destination Setting (section 4.6).
    fn apply_controller_destinations(&mut self, message: &controller_destination_setting::Message) {
        let channel = message.channel;
        if !self.is_routable(channel) {
            return;
        }
        let ranges = Ranges::from_destinations(message.destinations());
        let route = &mut self.routes[channel.index()];
        match message.source {
            ControlSource::ChannelPressure => route.channel_pressure = ranges,
            ControlSource::ControlChange(controller) => {
                let before = route.control_change.replace((controller, ranges));
                if let Some((before, _)) = before
                    && before != controller
                    && let Some(before) = ControllerNumber::new(before.get())
                {
                    self.reset_to_default(channel, before);
                }
            }
            ControlSource::PolyKeyPressure => {}
        }
        self.apply_pitch_control(channel);
    }

    /// Mutes the sounding notes of `channel` that were struck in `group`, telling each before
    /// the events of the Note On, and keeps `id`, the note just struck, as one of the group.
    fn mute_group(&mut self, channel: MidiChannel, group: ExclusiveGroup, id: Id) {
        let started = self.out.len();
        let mut index = 0;
        while index < self.grouped.len() {
            let (old, struck_in) = self.grouped[index];
            let notes = self.universal.channel_voice_receiver().channel_notes();
            let mutes = struck_in == group
                && notes
                    .sounding_notes()
                    .any(|(sounding, on, _)| sounding == old && on == channel);
            if mutes {
                let stop = channel_voice::Event::Note(midi1::Event::Stop(old));
                self.out
                    .push(Event::Universal(universal_receiver::Event::ChannelVoice(
                        stop,
                    )));
                self.universal.end(old);
                self.grouped.swap_remove(index);
            } else {
                index += 1;
            }
        }
        let muted = self.out.len() - started;
        self.out.rotate_right(muted);
        if self.grouped.len() == self.grouped.capacity() {
            // Fewer notes sound than there is room for, the new one among them.
            let notes = self.universal.channel_voice_receiver().channel_notes();
            self.grouped
                .retain(|&(kept, _)| notes.sounding_notes().any(|note| note.0 == kept));
        }
        self.grouped.push((id, group));
    }

    /// Reads one Universal System Exclusive message for this device
    /// ([`universal::Reader`] returns them): a GM System message resets it (see [the module
    /// docs](self)), and every other is the universal receiver's
    /// ([`universal_receiver::Receiver::receive_universal`]).
    pub fn receive_universal(&mut self, heard: Addressed) -> Response<'_, Id> {
        self.out.clear();
        let mut reply = None;
        if let Universal::NonRealTime(universal::NonRealTime::GeneralMidi(message)) = heard.message
        {
            let status = Status::from_mode(message);
            if status != Status::Initialized || self.config.initialized_mode.is_some() {
                // The device's own Master levels are its knob's, not a status (M1 p.57).
                let mut kept = *self.universal.master();
                master::reset_to_initial_status(&mut kept);
                self.universal.reset();
                // No tuning is kept, so no pitch moves.
                let _ = self.universal.set_master(kept);
                self.enter(status);
                self.out.push(Event::Reset(status));
            }
        } else if let Universal::RealTime(universal::RealTime::DeviceControl(
            device_control::Message::GlobalParameterControl(message),
        )) = heard.message
        {
            self.global_parameters(&message);
        } else if let Universal::RealTime(universal::RealTime::ControllerDestinationSetting(
            message,
        )) = heard.message
        {
            self.apply_controller_destinations(&message);
        } else if let Universal::RealTime(universal::RealTime::KeyBasedInstrumentControl(message)) =
            heard.message
        {
            self.apply_key_based_control(&message);
        } else {
            let response = self.universal.receive_universal(heard);
            reply = response.reply;
            self.out
                .extend(response.events.iter().map(|&event| Event::Universal(event)));
        }
        Response {
            events: &self.out,
            reply,
        }
    }

    /// The Reverb's parameters (section 4.4).
    #[must_use]
    pub fn reverb(&self) -> reverb::Parameters {
        self.reverb
    }

    /// The Chorus's parameters (section 4.5).
    #[must_use]
    pub fn chorus(&self) -> chorus::Parameters {
        self.chorus
    }

    /// What Controller Destination Setting routes the controllers of `channel` to (section
    /// 4.6): nothing on a Rhythm Channel that does not respond to it.
    #[must_use]
    pub fn controller_destinations(&self, channel: MidiChannel) -> Routing {
        if !self.is_routable(channel) {
            return Routing::default();
        }
        let route = self.routes[channel.index()];
        let positions = &self.positions[channel.index()];
        Routing {
            channel_pressure: route.channel_pressure,
            control_change: route
                .control_change
                .map(|(controller, ranges)| ControlChange {
                    controller,
                    ranges,
                    position: positions
                        .get(usize::from(controller.get()))
                        .copied()
                        .unwrap_or(ControlValue::MIN),
                }),
        }
    }

    /// What Key-Based Instrument Control set of `key` of `channel` (section 4.8): the presets
    /// on a Melody Channel that does not respond to it.
    #[must_use]
    pub fn key_controls(&self, channel: MidiChannel, key: NoteNumber) -> Controls {
        if self.is_keyed(channel) {
            self.keys[channel.index()][usize::from(key.get())]
        } else {
            Controls::PRESET
        }
    }

    /// The Pan of `key` of the Rhythm Channel `channel`: what a message gave it, else its
    /// Drum Set's preset ([`percussion::preset_pan`]). `None` on a Melody Channel, and for a
    /// key that sounds nothing and was given none.
    #[must_use]
    pub fn key_pan(&self, channel: MidiChannel, key: NoteNumber) -> Option<U7> {
        if !self.rhythm.contains(channel) {
            return None;
        }
        let drum_set = self.programs[channel.index()].number;
        self.key_controls(channel, key)
            .pan
            .or_else(|| percussion::preset_pan(drum_set, key))
    }

    /// What it has been told that outlives its notes, for [`restore`](Self::restore).
    /// Allocates the copy.
    ///
    /// SysEx7 packets part way through a message are the [`universal::Reader`]'s
    /// ([`is_receiving`](universal::Reader::is_receiving)): take no checkpoint then.
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        let Self {
            group: _,
            config: _,
            status,
            universal,
            rhythm,
            programs,
            reverb,
            chorus,
            routes,
            positions,
            keys,
            grouped: _,
            out: _,
        } = self;
        Checkpoint {
            universal: universal.checkpoint(),
            status: *status,
            rhythm: *rhythm,
            programs: *programs,
            reverb: *reverb,
            chorus: *chorus,
            routes: *routes,
            positions: positions.as_slice().into(),
            keys: keys.as_slice().into(),
        }
    }

    /// Stops every note and puts the receiver as it was when `checkpoint` was taken
    /// ([`universal_receiver::Receiver::restore`]), of a receiver built with the same
    /// [`Config`]: for a jump in what is played. Each event is a
    /// [`Stop`](tutti_midi1::receiver::Event::Stop); none says what moved, so read each
    /// Channel's role, pitch and controllers again. [`losses`](Self::losses) stay. It does not
    /// allocate.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch), with nothing changed, when
    /// the checkpoint's receiver had room for other tuning programs than this one.
    pub fn restore(
        &mut self,
        checkpoint: &Checkpoint,
    ) -> Result<&[Event<Id>], universal_receiver::CapacityMismatch> {
        let Checkpoint {
            universal,
            status,
            rhythm,
            programs,
            reverb,
            chorus,
            routes,
            positions,
            keys,
        } = checkpoint;
        let stops = self.universal.restore(universal)?;
        self.out.clear();
        self.out
            .extend(stops.iter().map(|&event| Event::Universal(event)));
        self.status = *status;
        self.rhythm = *rhythm;
        self.programs = *programs;
        self.reverb = *reverb;
        self.chorus = *chorus;
        self.routes = *routes;
        self.positions.copy_from_slice(positions);
        self.keys.copy_from_slice(keys);
        self.grouped.clear();
        Ok(&self.out)
    }

    /// The caller ends note `id` by a rule of its own
    /// ([`universal_receiver::Receiver::release`]).
    pub fn release(&mut self, id: Id) {
        self.universal.release(id);
    }

    /// The sound of note `id` is fading by a rule of the caller's own
    /// ([`universal_receiver::Receiver::fade`]).
    pub fn fade(&mut self, id: Id) {
        self.universal.fade(id);
    }

    /// The sound of note `id` has ended ([`universal_receiver::Receiver::end`]). A Rhythm
    /// Channel's note that takes no Note Off is forgotten with it.
    pub fn end(&mut self, id: Id) {
        self.universal.end(id);
    }

    /// Makes `channel` a `role` Channel, as the instrument marks it: what a Program Change with
    /// Bank 78H or 79H does on a [switchable Channel](Config::switchable_channels), with no
    /// program and for any Channel. No note is released and no controller reset. Says the
    /// [`Event::Role`] when the role moved. A GM System message returns every Channel to its
    /// status's role.
    pub fn set_role(&mut self, channel: MidiChannel, role: Role) -> &[Event<Id>] {
        self.out.clear();
        if role != self.role(channel) {
            self.switch_role(channel, role);
            self.keys[channel.index()] = [Controls::PRESET; KEYS];
        }
        &self.out
    }

    /// Puts `channel` in Mono or in Poly with no All Notes Off
    /// ([`universal_receiver::Receiver::set_mono`]). A Rhythm Channel stays polyphonic.
    pub fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        let mono = mono && !self.rhythm.contains(channel);
        self.universal.set_mono(channel, mono);
    }

    /// Returns the controllers of `channel` as Reset All Controllers does, leaving its pedals
    /// ([`universal_receiver::Receiver::reset_controllers`]): what a Member Channel of an MPE
    /// zone does, whose pedals are the Manager Channel's.
    pub fn reset_controllers(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.out.clear();
        let all = ControllerNumber::RESET_ALL_CONTROLLERS;
        // The pedals and switches stay where they are, as they stay down.
        let switches = usize::from(ControllerNumber::DAMPER_PEDAL.get())
            ..=usize::from(ControllerNumber::HOLD_2.get());
        let before = self.positions[channel.index()];
        self.track_controller_position(channel, all, ControlValue::MIN);
        self.positions[channel.index()][switches.clone()].copy_from_slice(&before[switches]);
        let events = self.universal.reset_controllers(channel);
        self.out
            .extend(events.iter().map(|&event| Event::Universal(event)));
        self.apply_pitch_control(channel);
        &self.out
    }

    /// Stops every note of `channel` and returns it to what the device's status gives it: its
    /// role, mode, program, pedals, controllers, Controller Destination Settings and
    /// Key-Based Instrument Controls
    /// ([`universal_receiver::Receiver::clear_channel`]). For a Channel whose use changes, as
    /// an MPE zone taking or leaving it does.
    pub fn clear_channel(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.out.clear();
        let mode = self.mode_of(self.status);
        let events = self.universal.clear_channel(channel);
        self.out
            .extend(events.iter().map(|&event| Event::Universal(event)));
        let index = channel.index();
        self.programs[index] = Selected::INITIAL;
        self.routes[index] = Route::default();
        self.positions[index] = initial_positions(mode.initial_values);
        self.keys[index] = [Controls::PRESET; KEYS];
        let role = if mode.rhythm_channels.contains(channel) {
            Role::Rhythm
        } else {
            Role::Melody
        };
        if role != self.role(channel) {
            self.switch_role(channel, role);
        }
        self.universal.reset_channel(channel, mode.initial_values);
        self.set_mono(channel, mode.mono);
        &self.out
    }

    /// Gives `channel`, which [`clear_channel`](Self::clear_channel) has just cleared, what
    /// `from` has been told: its program, pedals, controllers, tuning selection, Controller
    /// Destination Settings and where each routable controller is
    /// ([`universal_receiver::Receiver::copy_channel`]). Its Key-Based Instrument Controls stay
    /// as preset, since each names one Channel. For a Channel that enters the MPE zone of the
    /// Manager Channel `from`.
    #[cfg(feature = "mpe")]
    pub(crate) fn copy_channel(&mut self, from: MidiChannel, channel: MidiChannel) -> &[Event<Id>] {
        self.out.clear();
        let events = self.universal.copy_channel(from, channel);
        self.out
            .extend(events.iter().map(|&event| Event::Universal(event)));
        self.programs[channel.index()] = self.programs[from.index()];
        self.routes[channel.index()] = self.routes[from.index()];
        self.positions[channel.index()] = self.positions[from.index()];
        self.apply_pitch_control(channel);
        &self.out
    }

    /// The registered parameter the MIDI 1.0 input of `channel` has selected
    /// ([`universal_receiver::Receiver::selected_registered`]).
    #[must_use]
    pub fn selected_registered(&self, channel: MidiChannel) -> Option<Rpn> {
        self.universal.selected_registered(channel)
    }

    /// Turns off every voice of every Channel, a Rhythm Channel's too
    /// ([`universal_receiver::Receiver::turn_voices_off`]): how a GM2 device responds to
    /// Active Sensing (section 5.1), when its
    /// [`active_sensing::Monitor`](tutti_midi1::active_sensing::Monitor) says the input
    /// timed out.
    pub fn turn_voices_off(&mut self) -> &[Event<Id>] {
        self.out.clear();
        let events = self.universal.turn_voices_off();
        self.out
            .extend(events.iter().map(|&event| Event::Universal(event)));
        &self.out
    }

    /// Forgets every note, key and pedal position, and keeps everything else.
    pub fn forget_notes(&mut self) {
        self.universal.forget_notes();
    }

    /// Returns to the state [`new`](Self::new) gave, with the Master settings of every ID at
    /// their defaults; keeps the tuning programs and [`losses`](Self::losses). No message asks
    /// for this: a GM System message is [`receive_universal`](Self::receive_universal)'s.
    pub fn reset(&mut self) {
        self.universal.reset();
        self.enter(Status::Initialized);
    }

    /// Whether `channel` is a Melody or a Rhythm Channel now.
    #[must_use]
    pub fn role(&self, channel: MidiChannel) -> Role {
        if self.rhythm.contains(channel) {
            Role::Rhythm
        } else {
            Role::Melody
        }
    }

    /// The bank and program `channel` plays (sections 3.2 and 3.3.1). Every Channel starts at
    /// program 0 of bank 79H/00H, a Rhythm Channel of bank 78H/00H, and returns there on a GM
    /// System message and on [`reset`](Self::reset).
    ///
    /// A Bank Select is read here only from the Program Change it comes with: CC 0 and CC 32
    /// alone change nothing. A Program Change with no bank keeps the LSB. The MSB is always
    /// the role's: on a Channel that keeps its role whatever the Program Change's bank says,
    /// a bank that is neither 78H nor 79H gives its LSB within that role's set, as does 78H
    /// on a Melody Channel that cannot switch; 79H on such a Rhythm Channel changes neither
    /// the Drum Set nor the LSB.
    ///
    /// [`set_role`](Self::set_role) keeps the program number and LSB, now of the other set.
    #[must_use]
    pub fn program(&self, channel: MidiChannel) -> Program {
        self.program_as(channel, self.role(channel))
    }

    /// What `channel` keeps selected, as a program of a `role` Channel's set.
    fn program_as(&self, channel: MidiChannel, role: Role) -> Program {
        Self::program_of(self.programs[channel.index()], role)
    }

    /// `selected` as a program of a `role` Channel's set.
    fn program_of(selected: Selected, role: Role) -> Program {
        let msb = match role {
            Role::Melody => SOUND_SET_BANK,
            Role::Rhythm => PERCUSSION_BANK,
        };
        Program {
            bank: Bank {
                msb,
                lsb: selected.bank_lsb,
            },
            number: selected.number,
        }
    }

    /// Whether `channel` is a Rhythm Channel that does not respond to `message`, as General
    /// MIDI 2 recommends and [`Config::recommended_ignores`] asks: Modulation Depth,
    /// Portamento On/Off, the damper, Sostenuto, Soft, the Sound Controllers, RPN 0, 1, 2 and
    /// 5, Pitch Bend and Channel Pressure. A pedal or switch at a value that lifts it is not
    /// ignored.
    ///
    /// [`receive`](Self::receive) drops these itself. An instrument that applies a message
    /// apart from this receiver asks here first.
    #[must_use]
    pub fn ignores(&self, channel: MidiChannel, message: &ChannelVoice) -> bool {
        if !self.config.recommended_ignores || !self.rhythm.contains(channel) {
            return false;
        }
        match *message {
            ChannelVoice::ControlChange { controller, value } => match controller {
                ControllerNumber::DAMPER_PEDAL
                | ControllerNumber::PORTAMENTO_ON_OFF
                | ControllerNumber::SOSTENUTO
                | ControllerNumber::SOFT_PEDAL => value.to_u7().is_on(),
                // Modulation Depth, its LSB, and the Sound Controllers.
                _ => matches!(controller.get(), 1 | 33 | 71..=78),
            },
            ChannelVoice::ChannelPressure(_) | ChannelVoice::PitchBend(_) => true,
            ChannelVoice::RegisteredController { controller, .. }
            | ChannelVoice::RelativeRegisteredController { controller, .. } => matches!(
                controller,
                Rpn::PITCH_BEND_SENSITIVITY
                    | Rpn::CHANNEL_FINE_TUNING
                    | Rpn::CHANNEL_COARSE_TUNING
                    | Rpn::MODULATION_DEPTH_RANGE
            ),
            _ => false,
        }
    }

    /// Where the MIDI 1.0 input stands
    /// ([`universal_receiver::Receiver::parser_state`]).
    #[must_use]
    pub fn parser_state(&self) -> ParserState {
        self.universal.parser_state()
    }

    /// Puts the MIDI 1.0 input where `state` was read
    /// ([`universal_receiver::Receiver::restore_parser_state`]).
    pub fn restore_parser_state(&mut self, state: &ParserState) {
        self.universal.restore_parser_state(state);
    }

    /// The universal receiver: the tuning, the Master settings, and under it the keys, pedals,
    /// controllers and every note's pitch.
    #[must_use]
    pub fn universal_receiver(&self) -> &universal_receiver::Receiver<Id> {
        &self.universal
    }

    /// Stores `table` as tuning program `program` of `bank`, moving no sounding note
    /// ([`universal_receiver::Receiver::set_table`]).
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
        self.universal.set_table(bank, program, table)
    }

    /// Names tuning program `program` of `bank`
    /// ([`universal_receiver::Receiver::set_name`]).
    ///
    /// # Errors
    ///
    /// [`NoSuchTuning`] when there is no room for that bank or program.
    pub fn set_name(&mut self, bank: U7, program: U7, name: Name) -> Result<(), NoSuchTuning> {
        self.universal.set_name(bank, program, name)
    }

    /// Writes what brings a fresh receiver of the same configuration to this one's status and
    /// channels: each Channel's role, Drum Set and mode, and what
    /// [`channel_voice::Receiver::chase`](tutti_ump::receiver::Receiver::chase) carries. At most
    /// [`chase_messages`](Self::chase_messages) of its configuration's tuning
    /// [`Capacity`].
    ///
    /// Feed the successor every packet, in order: a Channel Voice message to
    /// [`receive`](Self::receive), and a SysEx7 packet through a [`universal::Reader`] to
    /// [`receive_universal`](Self::receive_universal).
    ///
    /// 1. A tuning dump of each tuning program that is not in equal temperament with a blank name,
    ///    or the Single Note Tuning Change of its keys where that is shorter; non-real-time
    ///    messages, which move no sounding note. 4 to 68 packets a program.
    ///
    ///    Then, when a GM1 or GM2 System On is what this receiver last read (no System Off or
    ///    [`reset`](Self::reset) since), that System On, to all devices: it alone gives a
    ///    Channel that cannot switch the role it now has, and it puts every Channel in the
    ///    status that the rest is compared with (section 4.9). The successor reports its
    ///    [`Event::Reset`] and its Master settings for all devices return to their defaults.
    ///    System Off, which returns a device to what a fresh receiver is in, is written only when
    ///    Channels play equal temperament where program 0 of bank 0 holds another tuning, as no
    ///    other message says so. That program goes after the System message when no Channel does,
    ///    since a store into it ends that equal temperament. Then,
    ///    for each effect that is not as it starts, the Global Parameter Control to all
    ///    devices: its type if that is not the initial one, and each parameter that is not the
    ///    type's. Then each Master Volume, Balance and Tuning that is not at its default, a Volume
    ///    or Balance to the ID it was set on: they are the device's, and no Channel message
    ///    carries them. Then each Channel's Scale/Octave Tuning, Channels of one tuning in one
    ///    message.
    /// 2. A Program Change with Bank 79H for each switchable Channel that the successor has as
    ///    a Rhythm Channel by then and that is a Melody Channel here or has been told
    ///    something.
    /// 3. What the channels have been told, mode first, the program of each other Melody
    ///    Channel that has one, then each Channel's Controller
    ///    Destination Settings, and the positions of the controllers one could route that
    ///    nothing above carries. Last, a Key-Based Instrument Control for each key not as
    ///    preset.
    /// 4. A Program Change with Bank 78H for each Rhythm Channel here whose role or Drum Set
    ///    the successor does not have by then.
    ///
    /// Parts 2 to 4 are in that order because the successor acts on what a Rhythm Channel
    /// ignores (a Mono Mode On, the wheel, a pedal) only while the Channel is a Melody Channel
    /// there, whatever the Channel started as. A Channel that cannot switch keeps the role the
    /// status gives it, so it has nothing that it would ignore.
    pub fn chase(&self, mut emit: impl FnMut(Ump)) {
        self.chase_sections(true, &mut emit);
    }

    /// The pieces of the [`chase`](Self::chase) of what this receiver has now, for a player
    /// that writes it over several calls: [`chase_piece`](Self::chase_piece) of each, in this
    /// order, writes the packets of the whole in the same order, provided that the receiver is
    /// told nothing between the first and the last.
    #[must_use]
    pub fn chase_pieces(&self) -> Pieces {
        Pieces::of_chase(self.universal.tuning().capacity(), self.stores_first())
    }

    /// Writes one `piece` of the chase. A [`Piece::Tuning`] is that program's tuning as a chase
    /// writes it, at most 68 packets, and nothing for a program a fresh receiver has so; a
    /// player that sends some programs late, those no Channel has selected, asks for each
    /// apart. The other pieces are written whole.
    pub fn chase_piece(&self, piece: Piece, mut emit: impl FnMut(Ump)) {
        self.chase_piece_routed(piece, true, &mut emit);
    }

    /// [`chase`](Self::chase), with each Channel's Controller Destination Settings and
    /// controller positions only when `routes`: a layer that orders them writes them itself
    /// ([`chase_route`](Self::chase_route)).
    pub(crate) fn chase_sections(&self, routes: bool, mut emit: impl FnMut(Ump)) {
        for piece in self.chase_pieces() {
            self.chase_piece_routed(piece, routes, &mut emit);
        }
    }

    /// Whether the chase writes program 0 of bank 0 before the System message: a store into it
    /// ends the equal temperament the message gives.
    fn stores_first(&self) -> bool {
        !self.universal.equal_tempered().is_empty()
    }

    fn chase_piece_routed(&self, piece: Piece, routes: bool, emit: &mut impl FnMut(Ump)) {
        match piece {
            Piece::System => self.chase_status(emit),
            Piece::Tuning { bank, program } => self.chase_program_tuning(bank, program, emit),
            Piece::Settings => self.chase_settings(routes, emit),
        }
    }

    /// Writes the General MIDI System message of the status, or the GM System Off that says
    /// which Channels play equal temperament.
    fn chase_status(&self, emit: &mut impl FnMut(Ump)) {
        let off = self.stores_first() && self.retunes(U7::MIN, U7::MIN);
        let system = self.status.message().or(off.then_some(gm::Mode::SystemOff));
        if let Some(message) = system {
            let message = universal::NonRealTime::GeneralMidi(message);
            self.chase_universal(Universal::NonRealTime(message), emit);
        }
    }

    /// Writes what follows the System message and the tuning programs.
    fn chase_settings(&self, routes: bool, emit: &mut impl FnMut(Ump)) {
        self.chase_effects(emit);
        let master = self.universal.master();
        self.chase_master(master, MasterSettings::changed(master), emit);
        self.chase_octaves(emit);
        let start = self.mode_of(self.status);
        let mono = if start.mono {
            MidiChannel::all()
                .filter(|&channel| !start.rhythm_channels.contains(channel))
                .collect()
        } else {
            Set::EMPTY
        };
        let lower = self.universal.channel_voice_receiver();
        let mut told = Set::<MidiChannel>::EMPTY;
        lower.chase_from(start.initial_values, mono, |ump| {
            if let Ok(Message::Midi2ChannelVoice(address, _)) = ump.decode() {
                told.insert(address.channel);
            }
        });
        let fresh = initial_positions(start.initial_values);
        for channel in MidiChannel::all() {
            let route = &self.routes[channel.index()];
            if route.control_change.is_some()
                || route.channel_pressure != Ranges::default()
                || self.moved_positions(channel, &fresh).next().is_some()
            {
                told.insert(channel);
            }
        }
        let melody_first: Set<MidiChannel> = (start.rhythm_channels
            & self.config.switchable_channels)
            .iter()
            .filter(|&channel| !self.rhythm.contains(channel) || told.contains(channel))
            .collect();
        for channel in melody_first {
            emit(self.chase_program(channel, Role::Melody));
        }
        let unmoved = ControllerState::new(start.initial_values);
        lower.chase_from(start.initial_values, mono, |ump| {
            emit(match ump.decode() {
                Ok(Message::Midi2ChannelVoice(address, voice)) => {
                    let voice = self.with_position(address.channel, voice, &unmoved);
                    Message::Midi2ChannelVoice(address, voice).into()
                }
                _ => ump,
            });
        });
        if self.stores_first() && self.retunes(U7::MIN, U7::MIN) {
            self.chase_selections(emit);
        }
        for channel in MidiChannel::all() {
            if !self.rhythm.contains(channel)
                && !melody_first.contains(channel)
                && self.programs[channel.index()] != Selected::INITIAL
            {
                emit(self.chase_program(channel, Role::Melody));
            }
        }
        if routes {
            for channel in MidiChannel::all() {
                self.chase_route(channel, false, emit);
            }
        }
        for channel in self.rhythm {
            if !start.rhythm_channels.contains(channel)
                || melody_first.contains(channel)
                || self.programs[channel.index()] != Selected::INITIAL
            {
                emit(self.chase_program(channel, Role::Rhythm));
            }
        }
        self.chase_keys(emit);
    }

    /// What it could not keep, cumulative ([`universal_receiver::Receiver::losses`]).
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.universal.losses()
    }

    /// Writes `message` to all devices as its SysEx7 packets.
    fn chase_universal(&self, message: Universal, emit: &mut impl FnMut(Ump)) {
        self.chase_to(Recipient::AllCall, message, emit);
    }

    /// Writes `message` to `to` as its SysEx7 packets.
    fn chase_to(&self, to: Recipient, message: Universal, emit: &mut impl FnMut(Ump)) {
        let addressed = Addressed {
            device_id: to,
            message,
        };
        let payload = addressed.payload();
        let payload = sysex7::Payload::from(payload.as_slice());
        sysex7::Packets::from_payload(self.group, payload).for_each(emit);
    }

    /// The Device Control messages that set each setting of `settings` to its value in
    /// `master`.
    fn chase_master(&self, master: &Master, settings: MasterSettings, emit: &mut impl FnMut(Ump)) {
        let ids = [Recipient::AllCall, Recipient::Device(self.config.device)];
        let mut send = |to, message| {
            let message = universal::RealTime::DeviceControl(message);
            self.chase_to(to, Universal::RealTime(message), emit);
        };
        for (slot, to) in ids.into_iter().enumerate() {
            if settings.volume[slot] {
                let value = master.volumes()[slot];
                send(to, device_control::Message::MasterVolume(value));
            }
            if settings.balance[slot] {
                let value = master.balances()[slot];
                send(to, device_control::Message::MasterBalance(value));
            }
        }
        // One tuning, whichever ID set it.
        if settings.fine {
            let value = master.fine_tuning();
            send(
                Recipient::AllCall,
                device_control::Message::MasterFineTuning(value),
            );
        }
        if settings.coarse {
            let value = master.coarse_tuning();
            send(
                Recipient::AllCall,
                device_control::Message::MasterCoarseTuning(value),
            );
        }
    }

    /// The Global Parameter Control that sets each effect that is not as it starts.
    fn chase_effects(&self, emit: &mut impl FnMut(Ump)) {
        let now = self.reverb;
        let start = reverb::Parameters::new(now.reverb_type);
        let reverb = [
            (now.reverb_type != reverb::Type::default())
                .then_some((reverb::TYPE, now.reverb_type.number())),
            (now.time != start.time).then_some((reverb::TIME, now.time)),
        ];
        self.chase_parameters(slot_path::reverb(), reverb, emit);
        let now = self.chorus;
        let start = chorus::Parameters::new(now.chorus_type);
        let differs = |parameter, now: U7, start| (now != start).then_some((parameter, now));
        let chorus = [
            (now.chorus_type != chorus::Type::default())
                .then_some((chorus::TYPE, now.chorus_type.number())),
            differs(chorus::MOD_RATE, now.mod_rate, start.mod_rate),
            differs(chorus::MOD_DEPTH, now.mod_depth, start.mod_depth),
            differs(chorus::FEEDBACK, now.feedback, start.feedback),
            differs(
                chorus::SEND_TO_REVERB,
                now.send_to_reverb,
                start.send_to_reverb,
            ),
        ];
        self.chase_parameters(slot_path::chorus(), chorus, emit);
    }

    /// One Global Parameter Control to `slot_path` with the pairs that are there, if any, in
    /// the one byte widths of sections 4.4 and 4.5.
    fn chase_parameters<const N: usize>(
        &self,
        slot_path: global_parameter_control::SlotPath,
        parameters: [Option<(u32, U7)>; N],
        emit: &mut impl FnMut(Ump),
    ) {
        const ONE_BYTE: (ParameterIdWidth, ValueWidth) = (
            ParameterIdWidth::new(1).unwrap(),
            ValueWidth::new(1).unwrap(),
        );
        let mut message = None;
        for (id, value) in parameters.into_iter().flatten() {
            let so_far = message.unwrap_or_else(|| {
                global_parameter_control::Message::new(slot_path, ONE_BYTE.0, ONE_BYTE.1)
            });
            // A handful of one byte pairs fit any message.
            let parameter = U28::new(id).map(|id| Parameter {
                id,
                value: U28::masked(value.get().into()),
            });
            message = Some(
                match parameter.map(|parameter| so_far.with_parameter(parameter)) {
                    Some(Ok(longer)) => longer,
                    _ => so_far,
                },
            );
        }
        if let Some(message) = message {
            let message = device_control::Message::GlobalParameterControl(message);
            let message = universal::RealTime::DeviceControl(message);
            self.chase_universal(Universal::RealTime(message), emit);
        }
    }

    /// Sets what Global Parameter Control says of the Reverb or the Chorus, a pair at a time.
    fn global_parameters(&mut self, message: &global_parameter_control::Message) {
        let values = message.parameters().iter().filter_map(|parameter| {
            let value = u8::try_from(parameter.value.get()).ok().and_then(U7::new)?;
            Some((parameter.id.get(), value))
        });
        if message.slot_path == slot_path::reverb() {
            values.for_each(|(id, value)| self.reverb.set(id, value));
        } else if message.slot_path == slot_path::chorus() {
            values.for_each(|(id, value)| self.chorus.set(id, value));
        }
    }

    /// A Key-Based Instrument Control for each key of each Channel that is not as preset.
    /// After every Program Change, which would return them.
    fn chase_keys(&self, emit: &mut impl FnMut(Ump)) {
        for channel in MidiChannel::all() {
            let keys = self.keys[channel.index()].iter();
            for (key, &controls) in (0..).zip(keys) {
                if controls == Controls::PRESET {
                    continue;
                }
                let Some(key) = NoteNumber::new(key) else {
                    continue;
                };
                let empty = key_based_instrument_control::Message::new(channel, key);
                // Four pairs fit any message.
                let message = controls.controls().fold(empty, |message, control| {
                    message.with_control(control).unwrap_or(message)
                });
                let message = universal::RealTime::KeyBasedInstrumentControl(message);
                self.chase_universal(Universal::RealTime(message), emit);
            }
        }
    }

    /// The positions of `channel`'s controllers that the rest of the chase does not write
    /// and that are not as `fresh` has them, a pedal or switch only while its position says
    /// what the channel note receiver does. A position the channel's state has too is told by
    /// the channel's chase: told again here, out of order, an MSB would lose its LSB.
    fn moved_positions<'a>(
        &'a self,
        channel: MidiChannel,
        fresh: &'a Positions,
    ) -> impl Iterator<Item = (ControllerNumber, ControlValue)> + 'a {
        let receiver = self.universal.channel_voice_receiver();
        let (notes, state) = (receiver.channel_notes(), receiver.channel(channel));
        let positions = &self.positions[channel.index()];
        let routed = self.routes[channel.index()]
            .control_change
            .map(|(controller, _)| controller.get());
        let unmoved = ControllerState::new(self.mode_of(self.status).initial_values);
        (1..ROUTABLE)
            .filter(move |&number| !is_chased_elsewhere(number) && Some(number) != routed)
            .filter_map(move |number| {
                let index = usize::from(number);
                let (now, then) = (positions[index], fresh[index]);
                let controller = ControllerNumber::new(number)?;
                let switch = match controller {
                    ControllerNumber::DAMPER_PEDAL => Some(notes.is_damper_down(channel)),
                    ControllerNumber::PORTAMENTO_ON_OFF => Some(notes.is_portamento_on(channel)),
                    ControllerNumber::SOFT_PEDAL => Some(notes.is_soft_down(channel)),
                    ControllerNumber::LEGATO_FOOTSWITCH => Some(notes.is_legato_on(channel)),
                    ControllerNumber::HOLD_2 => Some(notes.is_hold_2_down(channel)),
                    _ => None,
                };
                // The state has an MSB and LSB pair as 14 bits, and the position its MSB.
                let told = state.controller(controller);
                let in_state = now == told
                    || (controller.lsb().is_some() && now == ControlValue::from(told.to_u7()))
                    || self.pair_msb(channel, controller, &unmoved).is_some();
                (now != then && !in_state && switch.is_none_or(|on| on == now.is_on()))
                    .then_some((controller, now))
            })
    }

    /// The position of `controller` of `channel`, where the channel's chase from `fresh` writes
    /// it in the MSB message of a pair: the two agree in their top 7 bits, which is all the
    /// pair takes of that message. The bits below are those of the message that made the pair,
    /// before its LSB.
    fn pair_msb(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
        fresh: &ControllerState,
    ) -> Option<ControlValue> {
        let receiver = self.universal.channel_voice_receiver();
        let msb = receiver.channel(channel).chased_msb(fresh, controller)?;
        let position = *self.positions[channel.index()].get(usize::from(controller.get()))?;
        (position.to_u7() == msb.to_u7()).then_some(position)
    }

    /// `voice` of the chase of `channel`'s controllers from `fresh`, a pair's MSB message
    /// carrying the controller's position ([`pair_msb`](Self::pair_msb)): one message makes
    /// both, so nothing written after the pair has to mend either.
    pub(crate) fn with_position(
        &self,
        channel: MidiChannel,
        voice: ChannelVoice,
        fresh: &ControllerState,
    ) -> ChannelVoice {
        if let ChannelVoice::ControlChange { controller, .. } = voice
            && let Some(position) = self.pair_msb(channel, controller, fresh)
        {
            return ChannelVoice::control_change(controller, position);
        }
        voice
    }

    /// Writes a Controller Destination Setting that routes `controller` of `channel` nowhere,
    /// for a successor that routes another after it and so returns this one to its default.
    #[cfg(feature = "mpe")]
    pub(crate) fn chase_routing_away(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
        emit: &mut impl FnMut(Ump),
    ) {
        let Some(source) = controller_destination_setting::ControllerNumber::new(controller.get())
        else {
            return;
        };
        let source = ControlSource::ControlChange(source);
        let message = controller_destination_setting::Message::new(source, channel);
        let message = universal::RealTime::ControllerDestinationSetting(message);
        self.chase_universal(Universal::RealTime(message), emit);
    }

    /// Each controller's position on a Channel nothing was told in the device's status.
    pub(crate) fn fresh_positions(&self) -> Positions {
        initial_positions(self.mode_of(self.status).initial_values)
    }

    /// The values a Channel starts with in the device's status.
    #[cfg(feature = "mpe")]
    pub(crate) fn initial_values(&self) -> InitialValues {
        self.mode_of(self.status).initial_values
    }

    /// Where each routable controller of `channel` is.
    #[cfg(feature = "mpe")]
    pub(crate) fn positions(&self, channel: MidiChannel) -> &Positions {
        &self.positions[channel.index()]
    }

    /// `channel`'s Controller Destination Settings and controller positions. With
    /// `clear_pressure`, a Channel Pressure that is routed nowhere is said to be, for a
    /// successor that would have routed it by then.
    pub(crate) fn chase_route(
        &self,
        channel: MidiChannel,
        clear_pressure: bool,
        emit: &mut impl FnMut(Ump),
    ) {
        self.chase_pressure_routing(channel, clear_pressure, emit);
        self.chase_control_routing(channel, emit);
        self.chase_positions(channel, emit);
    }

    /// Where `channel`'s Channel Pressure is routed, as [`chase_route`](Self::chase_route)
    /// says it.
    pub(crate) fn chase_pressure_routing(
        &self,
        channel: MidiChannel,
        clear: bool,
        emit: &mut impl FnMut(Ump),
    ) {
        let ranges = self.routes[channel.index()].channel_pressure;
        if clear || ranges != Ranges::default() {
            self.chase_destinations(channel, ControlSource::ChannelPressure, ranges, emit);
        }
    }

    /// The Control Change `channel` routes, and where to.
    pub(crate) fn chase_control_routing(&self, channel: MidiChannel, emit: &mut impl FnMut(Ump)) {
        if let Some((controller, ranges)) = self.routes[channel.index()].control_change {
            let source = ControlSource::ControlChange(controller);
            self.chase_destinations(channel, source, ranges, emit);
        }
    }

    /// The Controller Destination Setting of `source` of `channel` with `ranges`.
    fn chase_destinations(
        &self,
        channel: MidiChannel,
        source: ControlSource,
        ranges: Ranges,
        emit: &mut impl FnMut(Ump),
    ) {
        let empty = controller_destination_setting::Message::new(source, channel);
        // Six pairs fit any message.
        let message = ranges.destinations().fold(empty, |message, destination| {
            message.with_destination(destination).unwrap_or(message)
        });
        let message = universal::RealTime::ControllerDestinationSetting(message);
        self.chase_universal(Universal::RealTime(message), emit);
    }

    /// Where `channel`'s routed controller is, and each other the rest of the chase does not
    /// write.
    pub(crate) fn chase_positions(&self, channel: MidiChannel, emit: &mut impl FnMut(Ump)) {
        let route = &self.routes[channel.index()];
        let address = Address {
            group: self.group,
            channel,
        };
        let fresh = self.fresh_positions();
        // The routed controller's position, which after its message is a position alone,
        // whatever its own job was left at.
        let routed = route.control_change.and_then(|(controller, _)| {
            let number = controller.get();
            let position = *self.positions[channel.index()].get(usize::from(number))?;
            Some((ControllerNumber::new(number)?, position))
        });
        for (controller, value) in routed
            .into_iter()
            .chain(self.moved_positions(channel, &fresh))
        {
            let message = ChannelVoice::control_change(controller, value);
            emit(Message::Midi2ChannelVoice(address, message).into());
        }
    }

    /// The Program Change that makes `channel` a `role` Channel with its program and bank LSB.
    fn chase_program(&self, channel: MidiChannel, role: Role) -> Ump {
        self.program_message(channel, role, self.programs[channel.index()])
    }

    /// The Program Change that selects `selected` on `channel` as a `role` Channel.
    fn program_message(&self, channel: MidiChannel, role: Role, selected: Selected) -> Ump {
        let program = Self::program_of(selected, role);
        let message = ChannelVoice::ProgramChange {
            program: program.number,
            bank: Some(program.bank),
        };
        let address = Address {
            group: self.group,
            channel,
        };
        Message::Midi2ChannelVoice(address, message).into()
    }

    /// What the Channels are in on entering `status`.
    fn mode_of(&self, status: Status) -> InitializedMode {
        match status {
            Status::Initialized => self.config.mode(),
            Status::Level1 | Status::Level2 => InitializedMode::general_midi_2(),
        }
    }

    /// Puts the Channels, their controllers reset by the caller, in `status`.
    fn enter(&mut self, status: Status) {
        let mode = self.mode_of(status);
        self.status = status;
        self.rhythm = mode.rhythm_channels;
        self.programs = [Selected::INITIAL; CHANNELS];
        self.reverb = reverb::Parameters::default();
        self.chorus = chorus::Parameters::default();
        self.routes = [Route::default(); CHANNELS];
        self.positions.fill(initial_positions(mode.initial_values));
        self.keys.fill([Controls::PRESET; KEYS]);
        for channel in MidiChannel::all() {
            if status != Status::Initialized {
                self.universal.reset_channel(channel, mode.initial_values);
            }
            let mono = mode.mono && !self.rhythm.contains(channel);
            self.universal.set_mono(channel, mono);
        }
        self.tune_melody_channels();
    }

    /// Only a Melody Channel's keys are pitches.
    fn tune_melody_channels(&mut self) {
        let rhythm = self.rhythm;
        let melody = MidiChannel::all().filter(|&channel| !rhythm.contains(channel));
        let events = self.universal.set_tuned_channels(melody.collect());
        self.out
            .extend(events.iter().map(|&event| Event::Universal(event)));
    }

    /// A Program Change (sections 3.2 and 3.3.1): on a switchable Channel its bank's role is
    /// taken, and a Rhythm Channel's program is its Drum Set. No note is released and no
    /// controller reset.
    fn program_change(&mut self, channel: MidiChannel, program: U7, bank: Option<Bank>) {
        let asked = bank.and_then(|bank| Role::from_bank_msb(bank.msb));
        let had = (self.role(channel), self.programs[channel.index()].number);
        if let Some(role) = asked
            && self.config.switchable_channels.contains(channel)
            && role != self.role(channel)
        {
            self.switch_role(channel, role);
        }
        // A Sound Set bank on a Channel that stays a Rhythm Channel names no Drum Set.
        if !(self.rhythm.contains(channel) && asked == Some(Role::Melody)) {
            let kept = &mut self.programs[channel.index()];
            kept.number = program;
            if let Some(bank) = bank {
                kept.bank_lsb = bank.lsb;
            }
        }
        // Section 4.8: a new Drum Set comes with its presets.
        let role = self.role(channel);
        let new_set = role == Role::Rhythm && had.1 != self.programs[channel.index()].number;
        if role != had.0 || new_set {
            self.keys[channel.index()] = [Controls::PRESET; KEYS];
        }
    }

    /// `channel` becomes a `role` Channel: said, and tuned or not as it now is.
    fn switch_role(&mut self, channel: MidiChannel, role: Role) {
        match role {
            Role::Rhythm => {
                self.rhythm.insert(channel);
            }
            Role::Melody => {
                self.rhythm.remove(channel);
            }
        }
        self.out.push(Event::Role { channel, role });
        self.tune_melody_channels();
    }

    /// What a Rhythm Channel reads of `message`.
    fn filter_for_rhythm_channel(
        &self,
        channel: MidiChannel,
        message: ChannelVoice,
    ) -> Option<ChannelVoice> {
        if self.ignores(channel, &message) {
            return None;
        }
        match message {
            ChannelVoice::ControlChange { controller, value } => match controller {
                // Section 3.5.6: its notes go off; the mode stays.
                ControllerNumber::MONO_MODE_ON if value.to_u7().get() == 1 => {
                    let off = ControllerNumber::ALL_NOTES_OFF;
                    Some(ChannelVoice::control_change(off, ControlValue::MIN))
                }
                ControllerNumber::LEGATO_FOOTSWITCH if value.to_u7().is_on() => None,
                _ => Some(message),
            },
            _ => Some(message),
        }
    }
}
