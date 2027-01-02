//! A General MIDI 2 device that reads messages and keeps track of what should sound.
//!
//! Give [`Receiver`] the messages that arrive on 16 channels. It tells you which notes to start,
//! change and stop, and it remembers each channel's settings. It makes no sound, has no voices,
//! starts no thread, takes no time and never waits.
//!
//! The messages are those of one [`Group`], a set of 16 channels. The rules are
//! General MIDI 2's (RP-024 with RP-036, RP-037 and RP-045).
//!
//! # Examples
//!
//! A Program Change with bank 78H turns channel 11 into a drum channel:
//!
//! ```
//! use core::num::NonZeroUsize;
//! use tutti_general_midi::channel::Role;
//! use tutti_general_midi::receiver::{Config, Receiver};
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
//! receiver.receive(eleven, program, 1, |_| None);
//! assert!(receiver.take_changes().roles.contains(eleven));
//! assert_eq!(receiver.role(eleven), Role::Rhythm);
//! ```
//!
//! # What to give it
//!
//! - A channel's messages, through [`receive`](Receiver::receive). A MIDI 1.0 message goes
//!   through [`translate`](Receiver::translate) first.
//! - The system messages that a [`universal::Reader`] returns for the device, through
//!   [`receive_universal`](Receiver::receive_universal).
//! - A timeout, through [`turn_voices_off`](Receiver::turn_voices_off) (Active Sensing, section
//!   5.1).
//!
//! # What General MIDI adds
//!
//! It builds on [`tutti_universal_sysex::receiver::Receiver`]
//! ([`universal_receiver`](Receiver::universal_receiver)). That one decides which notes sound,
//! reads each channel's messages, applies the tuning, the Master settings, Controller
//! Destination Setting and Key-Based Instrument Control, and keeps every value. Read those
//! there. A call here has that one's shape: [`receive`](Receiver::receive) answers the note,
//! [`next_event`](Receiver::next_event) what to do, and
//! [`take_changes`](Receiver::take_changes) what to read again. This one adds:
//!
//! - which channels play drums, and the bank their programs have
//!   ([`role`](Receiver::role), [`program`](Receiver::program));
//! - what a drum channel ignores, and the drums that cut each other off;
//! - what the GM System messages reset;
//! - the reverb and chorus settings ([`reverb`](Receiver::reverb), [`chorus`](Receiver::chorus));
//! - a drum's own pan ([`key_controls`](Receiver::key_controls), [`key_pan`](Receiver::key_pan)).
//!
//! # A device with a mode of its own
//!
//! A device of [`Modes::OwnAndGeneralMidi`] or [`Modes::Own`] that was told no GM System On is
//! a universal receiver: no Program Change switches a role, the damper catches nothing again and
//! every channel takes Key-Based Instrument Control. With [`InitializedMode::PLAIN`] a device
//! of [`Modes::OwnAndGeneralMidi`] gives the events and the values of a universal receiver for
//! any stream. GM System On puts it in General MIDI's state, and GM System Off takes it back to
//! the state of a new one. A device that has no General MIDI ([`Modes::Own`]) ignores all three,
//! so it is such a receiver always, one that routes nothing: it ignores a Controller Destination
//! Setting too (see [below](#controller-destination-setting)).
//!
//! A device of [`Modes::GeneralMidiWithOwnStart`] is the other kind: General MIDI's rules act
//! from power-up, and only the settings it starts with are its own.
//!
//! # Modes and levels
//!
//! [`Config::modes`] says whether the device has General MIDI, a mode of its own or both
//! ([`Modes`]), and whether its General MIDI is that of General MIDI 2, of Level 1 or of Lite
//! ([`GeneralMidi`]). What follows is a General MIDI 2 device but where it says otherwise.
//!
//! # Melody and Rhythm Channels
//!
//! A channel starts as the [`InitializedMode`] says. In General MIDI 2 only Channel 10 starts with
//! drums (sections 2.4 and 3.3.1).
//!
//! In General MIDI 2, on a [switchable channel](Level2::switchable_channels), by default 10 and
//! 11, a Program Change with bank 78H/xxH makes it a drum channel. Bank 79H/xxH makes it a melody
//! channel (section 3.3.1). [`Changes::roles`] says so.
//!
//! The Bank Select changes nothing until the Program Change. Neither one releases or mutes a note,
//! and neither resets a controller (sections 3.2 and 3.3.1).
//!
//! # A drum channel
//!
//! **Note Off is ignored.** The exceptions are note 88 of the Orchestra Set and notes 47 to 84 of
//! the SFX Set ([`percussion`], section 2.8.1). The kit that the channel has when the note starts
//! decides. Such a note goes on until you [end](Receiver::end) it, or an all-off message stops it.
//!
//! **It stays polyphonic**, so it plays many notes at once (Mode 4 is for melody channels, section
//! 2.5). A Mono Mode On with M of 1 only stops all notes (section 3.5.6), and so does one with M
//! of 0 where the device's own mode reads it. The Legato Footswitch does nothing.
//!
//! **Drums cut each other off.** A Note On mutes every sounding note of the channel in the same
//! group of the kit ([`percussion::exclusive_group`], section 2.8.1). You get a
//! [`Stop`](midi1::Event::Stop) before the new note starts. A note
//! keeps the group it was struck in, even after the kit changes.
//!
//! **No tuning moves its keys**: no key or Scale/Octave tuning and no Master Tuning (CA-025;
//! General MIDI 2 sections 4.2, 4.3 and 4.7).
//!
//! **Some messages are ignored** when [`Level2::recommended_ignores`] is on, as it is by default.
//! General MIDI 2 recommends this (sections 3.3, 3.4, 3.6 and 3.7). The list is:
//!
//! - Modulation Depth and Portamento On/Off;
//! - the damper and Sostenuto pedals;
//! - RPN 0, 1, 2 and 5;
//! - Pitch Bend and Channel Pressure.
//!
//! A pedal or switch still takes the value that lifts it. So none that was down before stays down.
//!
//! The channel's Volume, Expression and Pan are those of the whole kit (sections 3.3.4 to 3.3.6).
//!
//! # What your instrument decides
//!
//! The receiver keeps these values, and what they sound like is up to you.
//!
//! - **The Soft pedal** (CC 67, section 3.3.10) is kept as a position, on from 64 and off at
//!   first ([`midi1::Receiver::is_soft_down`](tutti_midi1::receiver::Receiver::is_soft_down)).
//!   Reset All Controllers and System On lift it. A drum channel ignores it.
//! - **The Sound Controllers** (CC 71 to 78, sections 3.3.11 to 3.3.18) are each channel's
//!   [`sound_controller`](tutti_midi_receiver::ChannelSettings::sound_controller). They
//!   start at no change. Reset All Controllers leaves them (RP-015). System On returns them to no
//!   change. A drum channel ignores them.
//! - **The reverb and chorus sends** (CC 91 and 93) start at 40 and 0.
//!   [`effect_send::level`](crate::effect_send::level) gives the loudness of one (sections 3.3.19
//!   and 3.3.20). Reset All Controllers leaves them.
//! - **The reverb and chorus settings** come from Global Parameter Control (sections 4.4 and 4.5).
//!   They start at Large Hall and Chorus 3, and return there after System On. It is one setting at
//!   a time, and a pair that the specification does not define is ignored (CA-024). The
//!   specification asks that it be sent while no sound plays, which this receiver does not check.
//!
//! # Controller Destination Setting
//!
//! It is the universal receiver's (CA-022):
//! [`controller_destinations`](universal_receiver::Receiver::controller_destinations) says what
//! a channel has, with where its controller is, and Pitch Control is applied to the notes. A
//! drum channel is routed nothing while [`Level2::recommended_ignores`] is on (section 4.6).
//! System On returns all channels to no routing.
//!
//! A device with no General MIDI ([`Modes::Own`]) ignores the message. CA-022 leaves the
//! response and the ranges to a recommended practice, and General MIDI 2 section 4.6 is the
//! only one. Every controller of such a device does its own job.
//!
//! # Key-Based Instrument Control
//!
//! A message sets the Volume, Pan, Reverb Send and Chorus Send of one drum (section 4.8), and the
//! universal receiver keeps it until the channel's program changes or System On.
//!
//! In General MIDI a melody channel does not respond to it, as section 4.8 recommends, while
//! [`Level2::recommended_ignores`] is on. [`key_pan`](Receiver::key_pan) is the pan a drum has:
//! its kit's own (Appendix B), until a message gives one.
//!
//! # GM System messages
//!
//! GM1 System On and GM2 System On (sections 4.9.1 and 4.9.2) put the device in General MIDI's
//! starting state:
//!
//! - no note sounds;
//! - every channel is in Mode 3 (section 2.5) with [`INITIAL_VALUES`];
//! - tuning is equal temperament;
//! - Channel 10 plays the Standard Set;
//! - the Master settings sent to all devices are back at their defaults, while those sent to this
//!   device stay (M1 p.57).
//!
//! GM System Off (section 4.9.3) returns a device with a mode of its own to the state of a new
//! one, the Master settings of every ID included. A device with no such mode is only General
//! MIDI and ignores it. A device without General MIDI ignores every GM System message. The stored tuning programs and their names stay: the section returns a
//! device to its mode and says nothing of what was stored in it, so a program that was stored
//! into can play otherwise than on a new device.
//!
//! Each one acted on is reported by [`Changes::status`]. You then mute every sound, the tails of
//! released notes too, without a click, within
//! [`RESET_DEADLINE`](crate::system_message::RESET_DEADLINE). The receiver's own state is already
//! reset when the call returns.
//!
//! # Capacity
//!
//! [`Receiver::new`] reserves all the memory, and no message read after that allocates. A
//! [checkpoint](Receiver::checkpoint), a copy and [`Receiver::chase`] do. It keeps at least
//! [`POLYPHONY`] notes (section 2.2), or [`Config::notes`] if that is more.

use alloc::vec::Vec;
use core::num::NonZeroUsize;
use tutti_midi_receiver::{PutBack, PutBacks};

use tutti_midi_receiver::LiftedPedals;
use tutti_midi_receiver::{self as channel_voice, ChannelItem, ChannelSettings, Event};
use tutti_midi_receiver::{NoteData, ParameterCapacity, ParserState, PerNoteCapacity};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_midi1::parameter_number::{PitchBendSensitivity, Rpn};
use tutti_midi1::receiver::{self as midi1, BasicChannels, Overlap, PedalsAndModes};
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::Group;
use tutti_ump::midi2::{Bank, ChannelVoice, ControlValue};
use tutti_units::{Losses, Semitones};
use tutti_universal_sysex::device_control;
use tutti_universal_sysex::device_control::global_parameter_control;
use tutti_universal_sysex::gm;
use tutti_universal_sysex::receiver as universal_receiver;
use tutti_universal_sysex::receiver::KeyValueCapacity;
use tutti_universal_sysex::scalable_polyphony::MipValue;
use tutti_universal_sysex::tuning::{Capacity, KeyTable, Name, NoSuchTuning};
use tutti_universal_sysex::{Addressed, DeviceId, Universal, universal};

use crate::channel::{PERCUSSION_BANK, Role, SOUND_SET_BANK};
use crate::key_based_instrument_control::Controls;
use crate::percussion::ExclusiveGroup;
use crate::system_message::Status;
use crate::{INITIAL_VALUES, POLYPHONY, chorus, master, percussion, reverb, slot_path};

mod chase;
#[cfg(feature = "mpe")]
pub(crate) use chase::{Sending, write_packet};

pub use chase::{ChaseCursor, ChaseRecord};

/// The number of MIDI Channels (section 2.3).
const CHANNELS: usize = 16;

/// [`crate::channel::DEFAULT_RHYTHM_CHANNEL`] alone, as the bit of its number.
const CHANNEL_10: Set<MidiChannel> = Set::from_bits(0b0000_0010_0000_0000).unwrap();

/// [`crate::channel::DEFAULT_RHYTHM_CHANNEL`] and [`crate::channel::SECOND_RHYTHM_CHANNEL`].
const CHANNELS_10_AND_11: Set<MidiChannel> = Set::from_bits(0b0000_0110_0000_0000).unwrap();

/// The modes a device has. It is what the device is; the [`Status`] is what it was last told
/// to be.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::receiver::{GeneralMidi, Modes};
///
/// assert_eq!(Modes::default(), Modes::GeneralMidi(GeneralMidi::default()));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modes {
    /// Exclusively General MIDI: the device starts in
    /// [`InitializedMode::general_midi_2`], and GM System Off changes none of its values (section
    /// 4.9.3). Its [`Status`] does go back to [`Status::Initialized`], so that a chase can tell
    /// whether the last System message it was told was an On.
    GeneralMidi(GeneralMidi),
    /// A mode of its own, where it starts, and General MIDI, which GM System On enters and GM
    /// System Off leaves (section 4.9.3).
    OwnAndGeneralMidi(InitializedMode, GeneralMidi),
    /// General MIDI with a start of its own: General MIDI's rules act from power-up, and the
    /// device starts with these settings. GM System On gives General MIDI's start
    /// ([`InitializedMode::general_midi_2`]), and GM System Off returns to these, with the
    /// rules still acting.
    ///
    /// Each channel starts with program 0 of its role's bank, as in General MIDI, whatever
    /// program the settings name. A device of [`GeneralMidi::Level1`] or
    /// [`GeneralMidi::Lite`] ignores Bank Select from power-up.
    ///
    /// # Examples
    ///
    /// A synthesizer with a bend range of its own, whose drum channels a bank switches at once:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// use tutti_general_midi::channel::Role;
    /// use tutti_general_midi::receiver::{Config, GeneralMidi, InitializedMode, Modes, Receiver};
    /// use tutti_midi1::{MidiChannel, U7};
    /// # use tutti_ump::Group;
    /// use tutti_ump::midi2::{Bank, ChannelVoice};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    ///
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let own = InitializedMode::PLAIN;
    /// let modes = Modes::GeneralMidiWithOwnStart(own, GeneralMidi::default());
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config.with_modes(modes));
    ///
    /// let channel_10 = MidiChannel::new(9).unwrap();
    /// assert_eq!(receiver.role(channel_10), Role::Melody);
    /// let drums = Bank { msb: U7::new(0x78).unwrap(), lsb: U7::MIN };
    /// let change = ChannelVoice::ProgramChange { program: U7::MIN, bank: Some(drums) };
    /// receiver.receive(channel_10, change, 1, |_| None);
    /// assert_eq!(receiver.role(channel_10), Role::Rhythm);
    /// ```
    GeneralMidiWithOwnStart(InitializedMode, GeneralMidi),
    /// A mode of its own and no General MIDI: the device ignores GM System On, GM2 System On,
    /// GM System Off and Controller Destination Setting, whose response only General MIDI 2
    /// defines (CA-022, section 4.6). With [`InitializedMode::PLAIN`] and
    /// [`PedalsAndModes::Apply`] it is a universal receiver that routes nothing.
    ///
    /// Only here can the pedals and mode messages be [kept](PedalsAndModes::Keep) without
    /// acting on the notes, for an instrument with rules of its own: General MIDI's rules need
    /// them to act.
    Own(InitializedMode, PedalsAndModes),
}

impl Modes {
    /// Whether the device is General MIDI alone, with no mode of its own to go back to: it
    /// ignores what GM System Off asks of the values.
    const fn is_exclusive(self) -> bool {
        self.own().is_none() && self.general_midi().is_some()
    }

    /// The device's own settings, where it has a mode of its own.
    const fn own(self) -> Option<InitializedMode> {
        match self {
            Self::GeneralMidi(_) => None,
            Self::OwnAndGeneralMidi(own, _)
            | Self::GeneralMidiWithOwnStart(own, _)
            | Self::Own(own, _) => Some(own),
        }
    }

    /// The level of General MIDI, where the device has General MIDI.
    const fn general_midi(self) -> Option<GeneralMidi> {
        match self {
            Self::GeneralMidi(level)
            | Self::OwnAndGeneralMidi(_, level)
            | Self::GeneralMidiWithOwnStart(_, level) => Some(level),
            Self::Own(..) => None,
        }
    }

    /// Whether the pedals and mode messages act on the notes.
    const fn pedals_and_modes(self) -> PedalsAndModes {
        match self {
            Self::GeneralMidi(_)
            | Self::OwnAndGeneralMidi(..)
            | Self::GeneralMidiWithOwnStart(..) => PedalsAndModes::Apply,
            Self::Own(_, pedals_and_modes) => pedals_and_modes,
        }
    }

    /// Whether General MIDI's rules wait for a GM System On: the device's mode of its own has
    /// none of them.
    const fn rules_wait(self) -> bool {
        matches!(self, Self::OwnAndGeneralMidi(..) | Self::Own(..))
    }
}

impl Default for Modes {
    fn default() -> Self {
        Self::GeneralMidi(GeneralMidi::default())
    }
}

/// The level of General MIDI a device implements. It is what the device is; the
/// [`Status`] is what it was last told to be.
///
/// A device of [`Level1`](Self::Level1) or [`Lite`](Self::Lite) ignores GM2 System On, has no
/// [switchable channel](Level2::switchable_channels) and ignores none of what General MIDI 2
/// [recommends](Level2::recommended_ignores). While it is in General MIDI it also ignores Bank
/// Select, and a Program Change on a Rhythm Channel, which is Channel 10 unless your instrument
/// [makes another one](Receiver::set_role) (GM1 Developer Guidelines p.11 and p.15, RP-033
/// section 3.2.2).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::receiver::{GeneralMidi, Level2};
///
/// assert_eq!(GeneralMidi::default(), GeneralMidi::Level2(Level2::new()));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GeneralMidi {
    /// General MIDI System Level 1: on a Rhythm Channel only keys 72 and 74, the Long Whistle
    /// and the Long Guiro, take Note Off (GM1 Developer Guidelines p.15). General MIDI 2 and
    /// General MIDI Lite let no key of the Standard Set take it.
    ///
    /// A General MIDI 2 device that reads GM1 System On is in the status
    /// [`Status::Level1`] and stays a device of [`Level2`](Self::Level2) (GM2 section 4.9.2):
    /// this value is not that status.
    Level1,
    /// General MIDI Lite: no key of a Rhythm Channel takes Note Off (RP-033 section 3.1.8.1),
    /// where the GM1 Developer Guidelines have keys 72 and 74 of a Level 1 device take it.
    Lite,
    /// General MIDI 2.
    Level2(Level2),
}

impl Default for GeneralMidi {
    fn default() -> Self {
        Self::Level2(Level2::new())
    }
}

/// What a device of General MIDI 2 chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Level2 {
    /// The channels that a Program Change with bank 78H or 79H switches between drums and melody.
    ///
    /// By default 10 and 11 (section 3.3.1). You may add others (section 2.4, optional). A DLS
    /// 2.2 device makes all 16 switchable (section 1.4.6).
    pub switchable_channels: Set<MidiChannel>,
    /// Whether drum channels also ignore what General MIDI 2 recommends they ignore.
    ///
    /// See [the module page](self).
    pub recommended_ignores: bool,
}

impl Level2 {
    /// The usual choices: channels 10 and 11 can switch, and drum channels ignore what is
    /// recommended.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::receiver::Level2;
    ///
    /// assert!(Level2::new().recommended_ignores);
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self {
            switchable_channels: CHANNELS_10_AND_11,
            recommended_ignores: true,
        }
    }

    /// Returns these choices with `channels` switchable between drums and melody.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::receiver::Level2;
    /// use tutti_midi_set::Set;
    /// use tutti_midi1::MidiChannel;
    ///
    /// let level = Level2::new().with_switchable_channels(Set::default());
    /// assert!(!level.switchable_channels.contains(MidiChannel::new(10).unwrap()));
    /// ```
    #[must_use]
    pub const fn with_switchable_channels(mut self, channels: Set<MidiChannel>) -> Self {
        self.switchable_channels = channels;
        self
    }

    /// Returns these choices with the recommended ignores on or off.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::receiver::Level2;
    ///
    /// assert!(!Level2::new().with_recommended_ignores(false).recommended_ignores);
    /// ```
    #[must_use]
    pub const fn with_recommended_ignores(mut self, ignores: bool) -> Self {
        self.recommended_ignores = ignores;
        self
    }
}

impl Default for Level2 {
    fn default() -> Self {
        Self::new()
    }
}

/// The settings a device starts with, and returns to on GM System Off (section 4.9.3).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::receiver::InitializedMode;
///
/// let mode = InitializedMode::general_midi_2();
/// assert!(!mode.mono);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InitializedMode {
    /// What each channel's controls start at.
    pub initial_values: ChannelSettings,
    /// Whether each channel starts in Mono, playing one note at a time (Mode 4).
    pub mono: bool,
    /// The channels that start with drums. They start polyphonic whatever `mono` says.
    pub rhythm_channels: Set<MidiChannel>,
}

impl InitializedMode {
    /// A universal receiver's start: [`ChannelSettings::DEFAULT`], Mode 3 and no drum channel.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::receiver::InitializedMode;
    ///
    /// assert!(InitializedMode::PLAIN.rhythm_channels.is_empty());
    /// ```
    pub const PLAIN: Self = Self {
        initial_values: ChannelSettings::DEFAULT,
        mono: false,
        rhythm_channels: Set::EMPTY,
    };

    /// Returns General MIDI 2's starting settings.
    ///
    /// These are [`INITIAL_VALUES`], Mode 3 (many notes at once) and drums on Channel 10 (sections
    /// 2.4, 2.5 and 3). A device that is only General MIDI starts here.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::receiver::InitializedMode;
    /// use tutti_midi1::MidiChannel;
    ///
    /// let mode = InitializedMode::general_midi_2();
    /// assert!(mode.rhythm_channels.contains(MidiChannel::new(9).unwrap()));
    /// ```
    #[must_use]
    pub const fn general_midi_2() -> Self {
        Self {
            initial_values: INITIAL_VALUES,
            mono: false,
            rhythm_channels: CHANNEL_10,
        }
    }
}

/// The choices a [`Receiver`] is built with.
///
/// [`Config::new`] gives the usual ones, and the `with_` methods change one each.
///
/// A device with [`InitializedMode::PLAIN`] as its own mode powers up as a universal receiver.
/// An exclusively General MIDI device ([`Modes::GeneralMidi`], the default) powers up in General
/// MIDI, as General MIDI 2 has it (section 4.9.3).
///
/// General MIDI's rules need the pedals and mode messages to act, so only a device without
/// General MIDI says otherwise, in [`Modes::Own`].
///
/// # Examples
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_general_midi::receiver::{Config, Modes};
/// use tutti_units::Semitones;
/// use tutti_universal_sysex::tuning::Capacity;
///
/// let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT)
///     .with_redamper(false);
/// assert!(config.sostenuto);
/// assert!(!config.redamper);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// The most notes it keeps at once, counting keys that are down and notes still sounding.
    ///
    /// A smaller number than [`POLYPHONY`] is raised to it.
    pub notes: NonZeroUsize,
    /// What a Mono channel does when a new note starts while one plays.
    pub mono_overlap: Overlap,
    /// Whether the Sostenuto pedal (CC 66) sustains notes, as General MIDI 2 requires (section
    /// 3.3.9).
    pub sostenuto: bool,
    /// Whether pressing the damper pedal after a Note Off catches the fading note again.
    ///
    /// This is an [`midi1::Event::Recapture`]. General MIDI 2 requires it of pianos and similar
    /// sounds (section 3.3.7). Apply it to those, and to a note louder than its sustain level.
    pub redamper: bool,
    /// The modes the device has: General MIDI, a mode of its own, or both.
    pub modes: Modes,
    /// How far a full Per-Note Pitch Bend reaches, until RPN 00/07 says otherwise.
    pub per_note_bend_range: Semitones,
    /// How many tuning banks, and programs in each, it can store.
    pub tuning: Capacity,
    /// The device's own ID, which its replies carry.
    pub device: DeviceId,
    /// Whether MIDI 1.0 input changes NRPNs, SoundFont's among them
    /// ([`channel_voice::Config::reads_nrpn`](tutti_midi_receiver::Config::reads_nrpn)).
    pub reads_nrpn: bool,
    /// The channels that take Channel Coarse Tuning (RPN 2): all of them at first. A DLS Level
    /// 1 device leaves out Channel 10.
    ///
    /// See [`channel_voice::Config::coarse_tuning_channels`](tutti_midi_receiver::Config::coarse_tuning_channels).
    /// The Rhythm Channels of General MIDI 2 ignore it as well where
    /// [`Level2::recommended_ignores`] is on.
    pub coarse_tuning_channels: Set<MidiChannel>,
    /// Who the device says it is when asked by an Identity Request. With `None` it answers
    /// none.
    pub identity: Option<IdentityReply>,
    /// How many Registered and Assignable Controllers' values the channels keep between them.
    pub parameters: ParameterCapacity,
    /// How many per-note values the Note Numbers keep between them.
    pub per_note_values: PerNoteCapacity,
    /// How many values of single keys to make room for.
    pub key_values: KeyValueCapacity,
    /// How many notes at once the instrument sounds, which a Scalable Polyphony table mutes
    /// channels by. 127 at first, which no value of a table is above.
    pub polyphony: MipValue,
}
impl Config {
    /// Creates the usual choices for a device that is only General MIDI 2, with room for `notes`
    /// notes.
    ///
    /// A Mono channel plays a new note legato, Sostenuto and re-damper are on, channels 10 and 11
    /// can switch, drum channels ignore what is recommended, and the device ID is
    /// [`DeviceId::DEFAULT`].
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_general_midi::receiver::{Config, Modes};
    /// use tutti_units::Semitones;
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// assert_eq!(config.modes, Modes::default());
    /// ```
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
            modes: Modes::GeneralMidi(GeneralMidi::Level2(Level2::new())),
            per_note_bend_range,
            tuning,
            device: DeviceId::DEFAULT,
            reads_nrpn: false,
            coarse_tuning_channels: Set::ALL,
            identity: None,
            parameters: ParameterCapacity::DEFAULT,
            per_note_values: PerNoteCapacity::DEFAULT,
            key_values: KeyValueCapacity::DEFAULT,
            polyphony: MipValue::MAX,
        }
    }

    /// Returns this configuration with `mono_overlap`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use tutti_midi1::receiver::Overlap;
    ///
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// assert_eq!(config.with_mono_overlap(Overlap::Legato), config);
    /// ```
    #[must_use]
    pub const fn with_mono_overlap(mut self, mono_overlap: Overlap) -> Self {
        self.mono_overlap = mono_overlap;
        self
    }

    /// Returns this configuration with the Sostenuto pedal on or off.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// assert!(!config.with_sostenuto(false).sostenuto);
    /// ```
    #[must_use]
    pub const fn with_sostenuto(mut self, sostenuto: bool) -> Self {
        self.sostenuto = sostenuto;
        self
    }

    /// Returns this configuration with re-damper on or off.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// assert!(!config.with_redamper(false).redamper);
    /// ```
    #[must_use]
    pub const fn with_redamper(mut self, redamper: bool) -> Self {
        self.redamper = redamper;
        self
    }

    /// Returns this configuration for a device with the modes `modes`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::receiver::PedalsAndModes;
    /// use tutti_general_midi::receiver::{InitializedMode, Modes};
    ///
    /// let plain = Modes::Own(InitializedMode::PLAIN, PedalsAndModes::Apply);
    /// assert_eq!(config.with_modes(plain).modes, plain);
    /// ```
    #[must_use]
    pub const fn with_modes(mut self, modes: Modes) -> Self {
        self.modes = modes;
        self
    }

    /// The System message that sets a device that was told none back to equal temperament:
    /// none for a device without General MIDI.
    const fn system_reset(&self) -> Option<gm::Mode> {
        match self.modes {
            Modes::GeneralMidi(GeneralMidi::Level2(_)) => Some(gm::Mode::Level2SystemOn),
            Modes::GeneralMidi(GeneralMidi::Level1 | GeneralMidi::Lite) => Some(gm::Mode::SystemOn),
            Modes::OwnAndGeneralMidi(..) | Modes::GeneralMidiWithOwnStart(..) => {
                Some(gm::Mode::SystemOff)
            }
            Modes::Own(..) => None,
        }
    }

    /// The channels a bank switches between drums and melody: none below General MIDI 2.
    const fn switchable_channels(&self) -> Set<MidiChannel> {
        match self.modes.general_midi() {
            Some(GeneralMidi::Level2(level)) => level.switchable_channels,
            Some(GeneralMidi::Level1 | GeneralMidi::Lite) | None => Set::EMPTY,
        }
    }

    /// Whether drum channels ignore what General MIDI 2 recommends: a device below General MIDI
    /// 2 ignores none of it.
    const fn recommended_ignores(&self) -> bool {
        match self.modes.general_midi() {
            Some(GeneralMidi::Level2(level)) => level.recommended_ignores,
            Some(GeneralMidi::Level1 | GeneralMidi::Lite) | None => false,
        }
    }

    /// Returns this configuration with `channels` taking Channel Coarse Tuning.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::MidiChannel;
    ///
    /// let channel_10 = MidiChannel::new(9).unwrap();
    /// let others = MidiChannel::all().filter(|&channel| channel != channel_10);
    /// let config = config.with_coarse_tuning_channels(others.collect());
    /// assert!(!config.coarse_tuning_channels.contains(channel_10));
    /// ```
    #[must_use]
    pub const fn with_coarse_tuning_channels(mut self, channels: Set<MidiChannel>) -> Self {
        self.coarse_tuning_channels = channels;
        self
    }

    /// Returns this configuration for a device that answers an Identity Request with
    /// `identity`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::device_inquiry::IdentityReply;
    ///
    /// let identity = IdentityReply::MIDI2_NON_COMMERCIAL;
    /// assert_eq!(config.with_identity(identity).identity, Some(identity));
    /// ```
    #[must_use]
    pub const fn with_identity(mut self, identity: IdentityReply) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Returns this configuration for the device ID `device`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// assert_eq!(config.with_device(DeviceId::DEFAULT), config);
    /// ```
    #[must_use]
    pub const fn with_device(mut self, device: DeviceId) -> Self {
        self.device = device;
        self
    }

    /// Returns a copy that reads NRPNs from MIDI 1.0 input, for an instrument with functions of
    /// its own, such as SoundFont's.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # use tutti_units::Semitones;
    /// # let config = Config::new(
    /// #     NonZeroUsize::new(16).unwrap(),
    /// #     Semitones::new(48.0),
    /// #     Capacity::DEFAULT,
    /// # );
    /// assert!(!config.reads_nrpn);
    /// assert!(config.with_nrpn().reads_nrpn);
    /// ```
    #[must_use]
    pub const fn with_nrpn(mut self) -> Self {
        self.reads_nrpn = true;
        self
    }

    /// Returns the most events that one call of a receiver built with this can report.
    ///
    /// Size a buffer with it if you copy the events out. It is the universal receiver's figure
    /// ([`universal_receiver::Config::max_events`]) and one more for every channel.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # use tutti_units::Semitones;
    /// # let config = Config::new(
    /// #     NonZeroUsize::new(16).unwrap(),
    /// #     Semitones::new(48.0),
    /// #     Capacity::DEFAULT,
    /// # );
    /// assert!(config.max_events() > 16);
    /// ```
    #[must_use]
    pub const fn max_events(&self) -> usize {
        self.universal_config(INITIAL_VALUES, false).max_events() + CHANNELS
    }

    fn mode(&self) -> InitializedMode {
        self.modes
            .own()
            .unwrap_or_else(InitializedMode::general_midi_2)
    }

    /// The settings a device in `status` starts and returns with.
    fn mode_of(&self, status: Status) -> InitializedMode {
        let mut mode = match status {
            Status::Initialized => self.mode(),
            Status::Level1 | Status::Level2 => InitializedMode::general_midi_2(),
        };
        mode.initial_values = mode
            .initial_values
            .with_per_note_pitch_bend_sensitivity(self.per_note_bend_range);
        mode
    }

    pub(crate) const fn kept_notes(&self) -> NonZeroUsize {
        match NonZeroUsize::new(POLYPHONY) {
            Some(least) if least.get() > self.notes.get() => least,
            _ => self.notes,
        }
    }

    const fn universal_config(
        &self,
        initial_values: ChannelSettings,
        mono: bool,
    ) -> universal_receiver::Config {
        let channel_notes = midi1::Config::new(self.kept_notes())
            .with_basic_channels(BasicChannels::Each { mono })
            .with_mono_overlap(self.mono_overlap)
            .with_sostenuto(self.sostenuto)
            .with_pedals_and_modes(self.modes.pedals_and_modes());
        let start = initial_values.with_per_note_pitch_bend_sensitivity(self.per_note_bend_range);
        let mut channel_voice = channel_voice::Config::new(channel_notes, start);
        channel_voice.reads_nrpn = self.reads_nrpn;
        channel_voice.coarse_tuning_channels = self.coarse_tuning_channels;
        channel_voice.parameters = self.parameters;
        channel_voice.per_note_values = self.per_note_values;
        let mut universal =
            universal_receiver::Config::new(channel_voice, self.tuning).with_device(self.device);
        universal.key_values = self.key_values;
        universal.polyphony = self.polyphony;
        universal.identity = self.identity;
        universal
    }

    fn own_universal_config(&self) -> universal_receiver::Config {
        let mode = self.mode();
        self.universal_config(mode.initial_values, mode.mono)
    }
}

/// What the messages changed, to read again, since [`Receiver::take_changes`] last took it.
///
/// # Examples
///
/// See [`Receiver::take_changes`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Changes {
    /// What the universal receiver keeps.
    pub universal: universal_receiver::Changes,
    /// The channels that changed between melody and drums.
    pub roles: Set<MidiChannel>,
    /// A GM System message reset the device. Every other field names everything it returned.
    ///
    /// Mute every sound, tails too, without a click, within
    /// [`RESET_DEADLINE`](crate::system_message::RESET_DEADLINE).
    pub status: bool,
    /// The reverb or chorus settings.
    pub effects: bool,
}

/// The instrument a channel plays: a bank and a program number.
///
/// On a drum channel the program is the drum kit. [`Receiver::program`] returns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Program {
    /// The bank: its MSB is the role's, and its LSB is that of the last Bank Select taken.
    ///
    /// The MSB is 79H ([`SOUND_SET_BANK`]) for melody and 78H ([`PERCUSSION_BANK`]) for drums.
    pub bank: Bank,
    /// The program number, counted from 0.
    pub number: U7,
}

/// The bank MSB of a role.
const fn bank_msb(role: Role) -> U7 {
    match role {
        Role::Melody => SOUND_SET_BANK,
        Role::Rhythm => PERCUSSION_BANK,
    }
}

/// The program number and Bank Select LSB `channel` of `receiver` has: 0 before a Program
/// Change.
pub(crate) fn selected<Id: Copy + Eq + core::hash::Hash>(
    receiver: &universal_receiver::Receiver<Id>,
    channel: MidiChannel,
) -> (U7, U7) {
    numbers(receiver.channel_voice_receiver().channel(channel).program())
}

/// The program number and Bank Select LSB of `program`: 0 where there is none.
pub(crate) fn numbers(program: Option<channel_voice::Program>) -> (U7, U7) {
    program.map_or((U7::MIN, U7::MIN), |program| {
        let lsb = program.bank.map_or(U7::MIN, |bank| bank.lsb);
        (program.number, lsb)
    })
}

/// Whether RP-024 has a drum channel ignore `message`.
fn recommended_ignore(message: &ChannelVoice) -> bool {
    match *message {
        ChannelVoice::ControlChange { controller, value } => match controller {
            ControllerNumber::DAMPER_PEDAL
            | ControllerNumber::PORTAMENTO_ON_OFF
            | ControllerNumber::SOSTENUTO
            | ControllerNumber::SOFT_PEDAL => value.to_u7().is_on(),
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

fn drain<Id: Copy + Eq + core::hash::Hash>(
    receiver: &mut universal_receiver::Receiver<Id>,
    out: &mut impl FnMut(Event<Id>),
) {
    while let Some(event) = receiver.next_event() {
        out(event);
    }
}

/// What General MIDI keeps beside the universal receiver, and its rules, applied to that
/// receiver: a live one, or the one a chase's record keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    status: Status,
    rhythm: Set<MidiChannel>,
    reverb: reverb::Parameters,
    chorus: chorus::Parameters,
    said: Said,
}

/// What messages said that the values do not show: a value said can be the one a new device
/// has, and a chase to an instrument with an unknown start writes it all the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Said {
    reverb_type: bool,
    reverb_time: bool,
    chorus_type: bool,
    mod_rate: bool,
    mod_depth: bool,
    feedback: bool,
    send_to_reverb: bool,
}

impl State {
    fn new() -> Self {
        Self {
            status: Status::Initialized,
            rhythm: Set::EMPTY,
            reverb: reverb::Parameters::default(),
            chorus: chorus::Parameters::default(),
            said: Said::default(),
        }
    }

    /// Whether General MIDI's rules act: not on a device whose mode of its own has none, until
    /// a GM System On.
    fn in_general_midi(&self, config: &Config) -> bool {
        self.status != Status::Initialized || !config.modes.rules_wait()
    }

    /// Whether the device answers as one of General MIDI Level 1 or Lite does: it is one, and it
    /// is in General MIDI.
    fn is_level_1(&self, config: &Config) -> bool {
        matches!(
            config.modes.general_midi(),
            Some(GeneralMidi::Level1 | GeneralMidi::Lite)
        ) && self.in_general_midi(config)
    }

    /// Whether a drum struck at `key`, in the kit `program`, takes its Note Off.
    fn takes_note_off(&self, config: &Config, program: U7, key: NoteNumber) -> bool {
        match config.modes.general_midi() {
            Some(GeneralMidi::Level1) if self.is_level_1(config) => matches!(key.get(), 72 | 74),
            Some(GeneralMidi::Lite) if self.is_level_1(config) => false,
            _ => percussion::takes_note_off(program, key),
        }
    }

    fn role(&self, channel: MidiChannel) -> Role {
        if self.rhythm.contains(channel) {
            Role::Rhythm
        } else {
            Role::Melody
        }
    }

    /// Tells `receiver` which channels tunings, routes and key values reach.
    fn apply_roles<Id: Copy + Eq + core::hash::Hash>(
        &self,
        config: &Config,
        receiver: &mut universal_receiver::Receiver<Id>,
        out: &mut impl FnMut(Event<Id>),
    ) {
        let all: Set<MidiChannel> = MidiChannel::all().collect();
        let melody: Set<MidiChannel> = MidiChannel::all()
            .filter(|&channel| !self.rhythm.contains(channel))
            .collect();
        receiver.set_tuned_channels(melody);
        drain(receiver, out);
        // CA-022 leaves the response to a recommended practice, and General MIDI 2 section 4.6
        // is the only one: a device without General MIDI takes no setting.
        let routed = if config.modes.general_midi().is_none() {
            Set::EMPTY
        } else if config.recommended_ignores() {
            melody
        } else {
            all
        };
        receiver.set_routed_channels(routed);
        drain(receiver, out);
        let keyed = if config.recommended_ignores() && self.in_general_midi(config) {
            self.rhythm
        } else {
            all
        };
        receiver.set_keyed_channels(keyed);
    }

    fn switch_role<Id: Copy + Eq + core::hash::Hash>(
        &mut self,
        config: &Config,
        receiver: &mut universal_receiver::Receiver<Id>,
        channel: MidiChannel,
        role: Role,
        changes: &mut Changes,
        out: &mut impl FnMut(Event<Id>),
    ) {
        match role {
            Role::Rhythm => {
                self.rhythm.insert(channel);
            }
            Role::Melody => {
                self.rhythm.remove(channel);
            }
        }
        changes.roles.insert(channel);
        receiver.clear_key_values(channel);
        self.apply_roles(config, receiver, out);
        self.set_start(config, receiver, channel, out);
    }

    /// Gives `channel` what it starts with in this status and role: in General MIDI, program 0
    /// of the role's bank.
    fn set_start<Id: Copy + Eq + core::hash::Hash>(
        &self,
        config: &Config,
        receiver: &mut universal_receiver::Receiver<Id>,
        channel: MidiChannel,
        out: &mut impl FnMut(Event<Id>),
    ) {
        let mut start = config.mode_of(self.status).initial_values;
        if self.in_general_midi(config) {
            let bank = Bank {
                msb: bank_msb(self.role(channel)),
                lsb: U7::MIN,
            };
            start = start.with_program(channel_voice::Program {
                bank: Some(bank),
                number: U7::MIN,
            });
        }
        receiver.set_start(channel, &start);
        drain(receiver, out);
    }

    fn set_mono<Id: Copy + Eq + core::hash::Hash>(
        &self,
        receiver: &mut universal_receiver::Receiver<Id>,
        channel: MidiChannel,
        mono: bool,
        out: &mut impl FnMut(Event<Id>),
    ) {
        receiver.set_mono(channel, mono && !self.rhythm.contains(channel));
        drain(receiver, out);
    }

    /// Resets `receiver` as a message or a System Reset puts the device in `status`.
    fn reset_to<Id: Copy + Eq + core::hash::Hash>(
        &mut self,
        config: &Config,
        receiver: &mut universal_receiver::Receiver<Id>,
        status: Status,
        out: &mut impl FnMut(Event<Id>),
    ) {
        self.status = status;
        // A GM System On keeps what was sent to the device's own ID. A reset and a GM System
        // Off leave the device as a new one.
        let kept = (status != Status::Initialized).then(|| {
            let mut kept = *receiver.master();
            master::reset_to_initial_status(&mut kept);
            kept
        });
        // The reset says nothing of what put values back: who asked for it does.
        let had = *receiver.channel_voice_receiver().put_backs();
        receiver.reset();
        receiver.set_put_backs(had);
        drain(receiver, out);
        if let Some(kept) = kept {
            receiver.set_master(kept);
            drain(receiver, out);
        }
        self.enter(config, receiver, status, out);
    }

    /// Gives `receiver`, just made or reset, `status`'s starting roles and channels.
    fn enter<Id: Copy + Eq + core::hash::Hash>(
        &mut self,
        config: &Config,
        receiver: &mut universal_receiver::Receiver<Id>,
        status: Status,
        out: &mut impl FnMut(Event<Id>),
    ) {
        let mode = config.mode_of(status);
        self.status = status;
        self.rhythm = mode.rhythm_channels;
        self.reverb = reverb::Parameters::default();
        self.chorus = chorus::Parameters::default();
        self.said = Said::default();
        for channel in MidiChannel::all() {
            // The channel was told nothing since the receiver was made or reset, so it has its
            // start whole.
            self.set_start(config, receiver, channel, out);
            self.set_mono(receiver, channel, mode.mono, out);
        }
        self.apply_roles(config, receiver, out);
    }

    fn ignores(&self, config: &Config, channel: MidiChannel, message: &ChannelVoice) -> bool {
        config.recommended_ignores() && self.rhythm.contains(channel) && recommended_ignore(message)
    }

    fn filtered(
        &self,
        config: &Config,
        channel: MidiChannel,
        message: ChannelVoice,
    ) -> Option<ChannelVoice> {
        let mono_on = |m: u8| {
            matches!(message, ChannelVoice::ControlChange { controller, value }
                if controller == ControllerNumber::MONO_MODE_ON && value.to_u7().get() == m)
        };
        if mono_on(0) && self.in_general_midi(config) {
            return None;
        }
        // Level 1 and Lite have no bank and no second drum kit.
        let message = match message {
            _ if !self.is_level_1(config) => message,
            ChannelVoice::ControlChange { controller, .. }
                if controller == ControllerNumber::BANK_SELECT
                    || controller == ControllerNumber::BANK_SELECT_LSB =>
            {
                return None;
            }
            ChannelVoice::ProgramChange { .. } if self.rhythm.contains(channel) => return None,
            ChannelVoice::ProgramChange { program, .. } => ChannelVoice::ProgramChange {
                program,
                bank: None,
            },
            _ => message,
        };
        if !self.rhythm.contains(channel) {
            return Some(message);
        }
        if self.ignores(config, channel, &message) {
            return None;
        }
        // A drum channel stays polyphonic: a Mono Mode On only stops its notes.
        if mono_on(1) || mono_on(0) {
            let off = ControllerNumber::ALL_NOTES_OFF;
            return Some(ChannelVoice::control_change(off, ControlValue::MIN));
        }
        match message {
            ChannelVoice::ControlChange { controller, value }
                if controller == ControllerNumber::LEGATO_FOOTSWITCH && value.to_u7().is_on() =>
            {
                None
            }
            _ => Some(message),
        }
    }

    #[expect(clippy::too_many_arguments, reason = "the message and where it goes")]
    fn receive<Id: Copy + Eq + core::hash::Hash>(
        &mut self,
        config: &Config,
        receiver: &mut universal_receiver::Receiver<Id>,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
        changes: &mut Changes,
        out: &mut impl FnMut(Event<Id>),
    ) -> Option<Id> {
        let message = self.filtered(config, channel, message)?;
        if let ChannelVoice::ProgramChange { bank, .. } = message
            && self.in_general_midi(config)
        {
            let asked = bank.and_then(|bank| Role::from_bank_msb(bank.msb));
            if let Some(role) = asked
                && config.switchable_channels().contains(channel)
                && role != self.role(channel)
            {
                self.switch_role(config, receiver, channel, role, changes, out);
            }
            // A drum channel that stays one takes no melody sound.
            if self.rhythm.contains(channel) && asked == Some(Role::Melody) {
                return None;
            }
        }
        let rhythm = self.rhythm.contains(channel);
        // Whether this message can press a pedal that was up.
        let presses = matches!(message, ChannelVoice::ControlChange { controller, .. }
            if controller == ControllerNumber::DAMPER_PEDAL)
            && !receiver
                .channel_voice_receiver()
                .channel_notes()
                .is_damper_down(channel);
        let note = receiver.receive(channel, message, id, choose);
        drain(receiver, out);
        match message {
            ChannelVoice::NoteOn { note: key, .. } if rhythm && note.is_some() => {
                if !self.takes_note_off(config, selected(receiver, channel).0, key) {
                    receiver.ignore_note_off(id);
                }
            }
            ChannelVoice::NoteOff { note: key, .. } if rhythm && note.is_none() => {
                receiver.receive_ignored_note_off(channel, key);
            }
            ChannelVoice::ControlChange { value, .. }
                if presses
                    && config.redamper
                    && value.to_u7().is_on()
                    && self.in_general_midi(config) =>
            {
                receiver.recapture(channel);
                drain(receiver, out);
            }
            _ => {}
        }
        note
    }

    fn receive_universal<Id: Copy + Eq + core::hash::Hash>(
        &mut self,
        config: &Config,
        receiver: &mut universal_receiver::Receiver<Id>,
        heard: Addressed,
        changes: &mut Changes,
        out: &mut impl FnMut(Event<Id>),
    ) -> Option<Addressed> {
        if let Universal::NonRealTime(universal::NonRealTime::GeneralMidi(message)) = heard.message
        {
            let status = Status::from_mode(message);
            // An exclusively General MIDI device changes nothing on a System Off (section
            // 4.9.3), but it is no longer as a System On left it: a chase tells the two apart.
            if status == Status::Initialized && config.modes.is_exclusive() {
                self.status = status;
                return None;
            }
            // A device without General MIDI ignores all three, and one of Level 1 or Lite does
            // not know GM2 System On.
            let ignored = match config.modes.general_midi() {
                None => true,
                Some(level) => status == Status::Level2 && !matches!(level, GeneralMidi::Level2(_)),
            };
            if !ignored {
                self.reset_to(config, receiver, status, out);
                receiver.count_put_back(PutBack::System);
                changes.status = true;
            }
            return None;
        }
        if let Universal::RealTime(universal::RealTime::DeviceControl(
            device_control::Message::GlobalParameterControl(message),
        )) = heard.message
        {
            changes.effects |= self.set_effects(&message);
        }
        let reply = receiver.receive_universal(heard);
        drain(receiver, out);
        reply
    }

    fn set_effects(&mut self, message: &global_parameter_control::Message) -> bool {
        let before = (self.reverb, self.chorus);
        let values = message.parameters().iter().filter_map(|parameter| {
            let value = u8::try_from(parameter.value.get()).ok().and_then(U7::new)?;
            Some((parameter.id.get(), value))
        });
        let said = &mut self.said;
        if message.slot_path == slot_path::reverb() {
            for (id, value) in values {
                self.reverb.set(id, value);
                match id {
                    // A type puts its time back.
                    reverb::TYPE if reverb::Type::from_number(value).is_some() => {
                        (said.reverb_type, said.reverb_time) = (true, true);
                    }
                    reverb::TIME => said.reverb_time = true,
                    _ => {}
                }
            }
        } else if message.slot_path == slot_path::chorus() {
            for (id, value) in values {
                self.chorus.set(id, value);
                match id {
                    chorus::TYPE if chorus::Type::from_number(value).is_some() => {
                        said.chorus_type = true;
                        said.mod_rate = true;
                        said.mod_depth = true;
                        said.feedback = true;
                        said.send_to_reverb = true;
                    }
                    chorus::MOD_RATE => said.mod_rate = true,
                    chorus::MOD_DEPTH => said.mod_depth = true,
                    chorus::FEEDBACK => said.feedback = true,
                    chorus::SEND_TO_REVERB => said.send_to_reverb = true,
                    _ => {}
                }
            }
        }
        before != (self.reverb, self.chorus)
    }
}

/// Every field naming everything, as after a reset.
fn everything() -> universal_receiver::Changes {
    let all: Set<MidiChannel> = MidiChannel::all().collect();
    let mut changes = universal_receiver::Changes::default();
    changes.base.channels = all;
    changes.base.items = ChannelItem::all().collect();
    changes.base.controllers = (0..=U7::MAX.get())
        .filter_map(ControllerNumber::new)
        .collect();
    changes.base.parameters = all;
    changes.master = true;
    changes.tuning = true;
    changes.routes = all;
    changes.keys = all;
    changes.dls = true;
    changes.mip = true;
    changes
}

/// What a chase's target was told: a universal receiver's record and what General MIDI keeps
/// beside it, each message read by General MIDI's rules.
///
/// A fresh one is a fresh target. [`Receiver::checkpoint`] copies a receiver into one, to
/// [`restore`](Receiver::restore) later.
///
/// # Examples
///
/// See [`Receiver::chase_paced`].
#[derive(Clone, Debug)]
pub struct Checkpoint {
    config: Config,
    universal: universal_receiver::Checkpoint,
    state: State,
    /// Whether an exclusively General MIDI target was told a System Off after a System On, and
    /// has not been returned to the start since. It may have taken the Off, so what it has of
    /// the values is not known.
    off_told: OffTold,
}

/// Who told a [`Checkpoint`] a System Off that its target may have taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OffTold {
    No,
    /// A walk alone, which writes the values after it.
    ByWalk,
    ByAnother,
}

impl Checkpoint {
    /// Returns a record of a fresh receiver built with `config`. It allocates.
    ///
    /// For an instrument that another song may have left anywhere, use
    /// [`for_unknown_instrument`](Self::for_unknown_instrument). `new` there gives no error and no
    /// count: the chase can only leave out what the source was told at a start value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Checkpoint, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert!(receiver.restore(&Checkpoint::new(config)).is_ok());
    /// ```
    #[must_use]
    pub fn new(config: Config) -> Self {
        let universal = universal_receiver::Checkpoint::new(config.own_universal_config());
        Self::with(config, universal)
    }

    /// Returns the record of an instrument that may stand anywhere, as
    /// [`universal_receiver::Checkpoint::for_unknown_instrument`] does.
    /// A chase to it writes all the source was told, also at the value a receiver starts with.
    ///
    /// Where the source was told a message that puts the device back (GM System On or Off) more
    /// often than this record was sent one, the chase sends a GM message first and what followed
    /// it after. It silences all that sounds, and General MIDI gives a device 100 ms after a
    /// System On, which the chase does not wait: pace it with `chase_paced`. A device without
    /// General MIDI is sent no GM message.
    ///
    /// Each message that puts values back, down to a Per-Note Management reset, goes this way:
    /// the record then has it, so a chase that follows sends nothing for it. A source built
    /// again from the packets of a chase has counted only what the chase sent.
    ///
    /// What the source never was told stays as the instrument has it, except where the chase has
    /// to write there for another reason: to write a parameter it selects its number.
    ///
    /// Keep one record for one source. A chase compares how often each of the two was put back,
    /// so take a new record for another source. One thing is not brought over: a jump back to
    /// before a message that put values back, to a place where the source counts no more of
    /// them than the record, does not undo what only such a message can, as the route of a
    /// Controller Destination Setting.
    ///
    /// A player that takes [`new`](Self::new) in its place gets no error and no count: its chase
    /// can leave out what was told at a start value.
    #[must_use]
    pub fn for_unknown_instrument(config: Config) -> Self {
        let universal = config.own_universal_config();
        let universal = universal_receiver::Checkpoint::for_unknown_instrument(universal);
        Self::with(config, universal)
    }

    fn with(config: Config, universal: universal_receiver::Checkpoint) -> Self {
        let mut record = Self {
            config,
            universal,
            state: State::new(),
            off_told: OffTold::No,
        };
        record.enter_initialized();
        record
    }

    /// Brings the General MIDI part, and what it sets of the universal record, to where a
    /// receiver starts.
    fn enter_initialized(&mut self) {
        self.state = State::new();
        let record = self.universal.record_mut();
        self.state
            .enter(&self.config, record, Status::Initialized, &mut |_| {});
        let _ = record.take_changes();
        self.off_told = OffTold::No;
    }

    /// Makes this record that of a fresh target again, in place: it allocates nothing. What
    /// [`set_reset_lists`](Self::set_reset_lists) gave it stays.
    ///
    /// Call it once the target is back at the start and a fresh chase is to write all it would
    /// write to a fresh one.
    ///
    /// For a target that others have sent to since, which may stand anywhere, call
    /// [`forget_instrument`](Self::forget_instrument) in its place.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Checkpoint, Config};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut told = Checkpoint::new(config);
    /// told.record_sent(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX));
    /// told.reset();
    /// ```
    pub fn reset(&mut self) {
        self.universal.reset();
        // The target has had one more reset, as the instrument that reads it has.
        self.universal.record_mut().count_put_back(PutBack::System);
        self.enter_initialized();
    }

    /// Forgets all the target was sent, as something else may have sent to it since: the record
    /// is then that of [`for_unknown_instrument`](Self::for_unknown_instrument), and the next
    /// chase writes all the source was told, the System messages among it. It allocates
    /// nothing.
    ///
    /// The configuration, the Reset All Controllers lists and the losses stay, as
    /// [`reset`](Self::reset) keeps them. `reset` is for a target that was itself reset: it
    /// keeps how many messages that put values back the target was sent, and this forgets that.
    /// Begin a new [`ChaseCursor`] for the next chase, and a new
    /// [`universal::Reader`] for what you send: a
    /// System Exclusive message open in the old one would go on into the forgotten record.
    ///
    /// What the record held of the target is gone, so a chase to the start has nothing of it to
    /// return. Where only one channel changed, [`forget_channel`](Self::forget_channel) keeps
    /// the rest.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Checkpoint, Config};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// sent.forget_instrument();
    /// ```
    pub fn forget_instrument(&mut self) {
        self.universal.forget_instrument();
        self.enter_initialized();
    }

    /// Reads a MIDI 1.0 message of `channel` as the target does
    /// ([`universal_receiver::Checkpoint::translate`]).
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        self.universal.translate(channel, message)
    }

    /// Forgets what the target's `channel` was told: for a channel that changed with no
    /// message to show it, as by hand at the instrument, or by a profile turned on. The next chase
    /// writes all the source was told there
    /// ([`universal_receiver::Checkpoint::forget_channel`]). Where anything may have changed,
    /// use [`forget_instrument`](Self::forget_instrument).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Checkpoint, Config};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut sent = Checkpoint::new(config);
    /// sent.forget_channel(MidiChannel::MIN);
    /// ```
    pub fn forget_channel(&mut self, channel: MidiChannel) {
        self.universal.forget_channel(channel);
    }

    /// Takes a channel message sent to the target.
    pub fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        let record = self.universal.record_mut();
        let _ = self.state.receive(
            &self.config,
            record,
            channel,
            message,
            0,
            |_| None,
            &mut Changes::default(),
            &mut |_| {},
        );
    }

    /// Takes a Universal message sent to the target.
    pub fn record_sent_universal(&mut self, sent: &Addressed) {
        // A dump request's reply is the target's to make.
        let _ = self.read_universal(*sent);
    }

    /// Reads `sent` as the target does, and returns what it replies and whether it was a System
    /// message that reset it.
    fn read_universal(&mut self, sent: Addressed) -> (Option<Addressed>, bool) {
        let before = self.state.status;
        let record = self.universal.record_mut();
        let mut changes = Changes::default();
        let reply =
            self.state
                .receive_universal(&self.config, record, sent, &mut changes, &mut |_| {});
        if changes.status {
            self.off_told = OffTold::No;
        } else if before != Status::Initialized && self.state.status == Status::Initialized {
            self.off_told = OffTold::ByAnother;
        }
        (reply, changes.status)
    }

    /// Sets the Reset All Controllers lists the target has on `channel`
    /// ([`universal_receiver::Checkpoint::set_reset_lists`]).
    ///
    /// # Errors
    ///
    /// The third list, if there are more than two.
    pub fn set_reset_lists(
        &mut self,
        channel: MidiChannel,
        lists: channel_voice::ResetLists,
    ) -> Result<(), &'static channel_voice::ResetList> {
        self.universal.set_reset_lists(channel, lists)
    }

    /// Returns how many things it could not keep
    /// ([`universal_receiver::Checkpoint::losses`]).
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.universal.losses()
    }

    /// What a layer over this receiver does to its record, as it does to its receiver.
    #[cfg(feature = "mpe")]
    pub(crate) fn record_mut(&mut self) -> &mut universal_receiver::Receiver<u8> {
        self.universal.record_mut()
    }

    /// [`record_sent_universal`](Self::record_sent_universal), and whether it was a System
    /// message that reset.
    #[cfg(feature = "mpe")]
    pub(crate) fn record_universal_and_reset(
        &mut self,
        sent: Addressed,
    ) -> (Option<Addressed>, bool) {
        self.read_universal(sent)
    }

    #[cfg(feature = "mpe")]
    pub(crate) fn set_role(&mut self, channel: MidiChannel, role: Role) {
        if role != self.state.role(channel) {
            let record = self.universal.record_mut();
            self.state.switch_role(
                &self.config,
                record,
                channel,
                role,
                &mut Changes::default(),
                &mut |_| {},
            );
        }
    }

    #[cfg(feature = "mpe")]
    pub(crate) fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        let record = self.universal.record_mut();
        self.state.set_mono(record, channel, mono, &mut |_| {});
    }

    #[cfg(feature = "mpe")]
    pub(crate) fn clear_channel(&mut self, channel: MidiChannel) {
        let mode = self.config.mode_of(self.state.status);
        let role = if mode.rhythm_channels.contains(channel) {
            Role::Rhythm
        } else {
            Role::Melody
        };
        self.universal.record_mut().clear_channel(channel);
        self.set_role(channel, role);
        self.universal.record_mut().reset_channel(channel);
        self.set_mono(channel, mode.mono);
    }
}

/// A General MIDI 2 device, reading the messages of one Group.
///
/// See [the module page](self).
#[derive(Debug)]
pub struct Receiver<Id> {
    config: Config,
    universal: universal_receiver::Receiver<Id>,
    state: State,
    /// The kit group each sounding drum note was struck in.
    grouped: Vec<(Id, ExclusiveGroup)>,
    out: Vec<Event<Id>>,
    given: usize,
    changes: Changes,
    /// A System message reset the device since the changes were last taken.
    all_changed: bool,
    refused_events: Losses,
}

impl<Id: Copy + Eq + core::hash::Hash> Clone for Receiver<Id> {
    fn clone(&self) -> Self {
        let mut grouped = Vec::with_capacity(self.grouped.capacity());
        grouped.extend_from_slice(&self.grouped);
        let mut out = Vec::with_capacity(self.out.capacity());
        out.extend_from_slice(&self.out);
        Self {
            config: self.config,
            universal: self.universal.clone(),
            state: self.state,
            grouped,
            out,
            given: self.given,
            changes: self.changes,
            all_changed: self.all_changed,
            refused_events: self.refused_events,
        }
    }
}

/// Where a call puts its events: the room made for them, the rest counted.
fn sink<'a, Id>(
    out: &'a mut Vec<Event<Id>>,
    refused: &'a mut Losses,
) -> impl FnMut(Event<Id>) + 'a {
    move |event| {
        if out.len() < out.capacity() {
            out.push(event);
        } else {
            *refused += Losses::lost(1);
        }
    }
}

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
    /// Creates a receiver of `group`'s channels, in its starting settings.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert_eq!(receiver.config(), config);
    /// ```
    #[must_use]
    pub fn new(group: Group, config: Config) -> Self {
        let universal = universal_receiver::Receiver::new(group, config.own_universal_config());
        let mut receiver = Self {
            config,
            universal,
            state: State::new(),
            grouped: Vec::with_capacity(config.kept_notes().get()),
            out: Vec::with_capacity(config.max_events()),
            given: 0,
            changes: Changes::default(),
            all_changed: false,
            refused_events: Losses::default(),
        };
        receiver.state.enter(
            &config,
            &mut receiver.universal,
            Status::Initialized,
            &mut |_| {},
        );
        let _ = receiver.universal.take_changes();
        receiver
    }

    /// Returns the choices it was built with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
    }

    fn begin(&mut self) {
        self.out.clear();
        self.given = 0;
    }

    /// Returns the next event of the last call, in order.
    ///
    /// Take them all before the next call: it drops what is left.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let on = ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::CENTER);
    /// assert_eq!(receiver.receive(MidiChannel::MIN, on, 1, |_| None), Some(1));
    /// assert!(receiver.next_event().is_some());
    /// assert!(receiver.next_event().is_none());
    /// ```
    pub fn next_event(&mut self) -> Option<Event<Id>> {
        let event = self.out.get(self.given).copied()?;
        self.given += 1;
        Some(event)
    }

    /// Returns what changed since the last call of this, and forgets it.
    ///
    /// A GM System message names everything it returned.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Bank, ChannelVoice};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let drums = Bank { msb: U7::new(0x78).unwrap(), lsb: U7::MIN };
    /// let program = ChannelVoice::ProgramChange { program: U7::MIN, bank: Some(drums) };
    /// let eleven = MidiChannel::new(10).unwrap();
    /// receiver.receive(eleven, program, 1, |_| None);
    /// assert!(receiver.take_changes().roles.contains(eleven));
    /// assert!(receiver.take_changes().roles.is_empty());
    /// ```
    pub fn take_changes(&mut self) -> Changes {
        let mut changes = core::mem::take(&mut self.changes);
        changes.universal = self.universal.take_changes();
        if core::mem::take(&mut self.all_changed) {
            changes.universal = everything();
        }
        changes
    }

    /// Turns a MIDI 1.0 message of `channel` into MIDI 2.0, ready for [`receive`](Self::receive).
    ///
    /// See [`universal_receiver::Receiver::translate`].
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        self.universal.translate(channel, message)
    }

    /// Reads one channel message.
    ///
    /// A Note On starts the note `id`. Returns the note it was about, if any. The `choose`
    /// closure is that of [`universal_receiver::Receiver::receive`]. General MIDI's rules apply
    /// (see [the module page](self)). What to do is read with
    /// [`next_event`](Self::next_event), and what to read again with
    /// [`take_changes`](Self::take_changes).
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        self.begin();
        let note = self.state.receive(
            &self.config,
            &mut self.universal,
            channel,
            message,
            id,
            choose,
            &mut self.changes,
            &mut sink(&mut self.out, &mut self.refused_events),
        );
        if let ChannelVoice::NoteOn { note: key, .. } = message
            && note.is_some()
        {
            self.grouped.retain(|&(old, _)| old != id);
            if self.state.rhythm.contains(channel) {
                let kit = selected(&self.universal, channel).0;
                if let Some(group) = percussion::exclusive_group(kit, key) {
                    self.mute_group(channel, group, id);
                }
            }
        }
        note
    }

    /// Stops the sounding drums of `group` on `channel`, before the new note `id` starts.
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
                let stop = Event::Note(midi1::Event::Stop(old));
                sink(&mut self.out, &mut self.refused_events)(stop);
                self.universal.end(old);
                self.grouped.swap_remove(index);
            } else {
                index += 1;
            }
        }
        let muted = self.out.len() - started;
        self.out.rotate_right(muted);
        if self.grouped.len() == self.grouped.capacity() {
            // Ids whose sound is over go first; every other holds one of the kept notes.
            let notes = self.universal.channel_voice_receiver().channel_notes();
            self.grouped
                .retain(|&(kept, _)| notes.sounding_notes().any(|note| note.0 == kept));
        }
        if self.grouped.len() < self.grouped.capacity() {
            self.grouped.push((id, group));
        }
    }

    /// Reads one system message for this device, as a [`universal::Reader`] returns it, and
    /// returns the message to send back, if one is asked for.
    ///
    /// A GM System message resets the device (see [the module page](self)). Every other message
    /// goes to [`universal_receiver::Receiver::receive_universal`], and the reverb's and
    /// chorus's settings are kept here too.
    pub fn receive_universal(&mut self, heard: Addressed) -> Option<Addressed> {
        self.read_universal(heard).0
    }

    /// [`receive_universal`](Self::receive_universal), and whether the message reset the device.
    fn read_universal(&mut self, heard: Addressed) -> (Option<Addressed>, bool) {
        self.begin();
        let mut changes = Changes::default();
        let rhythm = self.state.rhythm;
        let reply = self.state.receive_universal(
            &self.config,
            &mut self.universal,
            heard,
            &mut changes,
            &mut sink(&mut self.out, &mut self.refused_events),
        );
        if changes.status {
            self.grouped.clear();
            self.all_changed = true;
            // A reset returns the effects and the roles as well.
            changes.effects = true;
            let now = self.state.rhythm;
            changes.roles = (rhythm - now).union(now - rhythm);
        }
        self.changes.status |= changes.status;
        self.changes.effects |= changes.effects;
        self.changes.roles = self.changes.roles.union(changes.roles);
        (reply, changes.status)
    }

    /// Returns the status the last GM System message put the device in.
    #[must_use]
    pub fn status(&self) -> Status {
        self.state.status
    }

    /// Returns the reverb's settings (section 4.4).
    #[must_use]
    pub fn reverb(&self) -> reverb::Parameters {
        self.state.reverb
    }

    /// Returns the chorus's settings (section 4.5).
    #[must_use]
    pub fn chorus(&self) -> chorus::Parameters {
        self.state.chorus
    }

    /// Returns what has been set for drum `key` of `channel` (section 4.8).
    ///
    /// A melody channel that does not respond to the setting reports the starting settings.
    #[must_use]
    pub fn key_controls(&self, channel: MidiChannel, key: NoteNumber) -> Controls {
        let mut controls = Controls::PRESET;
        for control in self.universal.key_values(channel, key) {
            controls.set(control);
        }
        controls
    }

    /// Returns where drum `key` of `channel` sits between left and right.
    ///
    /// A message's pan wins over the kit's own ([`percussion::preset_pan`]). It is `None` on a
    /// melody channel, and for a key that sounds nothing and was given no pan.
    #[must_use]
    pub fn key_pan(&self, channel: MidiChannel, key: NoteNumber) -> Option<U7> {
        if !self.state.rhythm.contains(channel) {
            return None;
        }
        let kit = selected(&self.universal, channel).0;
        self.key_controls(channel, key)
            .pan
            .or_else(|| percussion::preset_pan(kit, key))
    }

    /// Copies what the receiver has been told, to [`restore`](Self::restore) later. It
    /// allocates.
    ///
    /// A system message split over several packets is the [`universal::Reader`]'s to keep
    /// ([`is_receiving`](universal::Reader::is_receiving)). Take no checkpoint while one is part
    /// way.
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            config: self.config,
            universal: self.universal.checkpoint(),
            state: self.state,
            off_told: OffTold::No,
        }
    }

    /// Stops every note and returns to how things were when `checkpoint` was taken.
    ///
    /// Use it to jump to another place in what is played. The receiver must be built with the
    /// same [`Config`]. Each event is a [`Stop`](tutti_midi1::receiver::Event::Stop). None says
    /// what moved, so read each channel's role, pitch and controllers again.
    /// [`losses`](Self::losses) stay. It does not allocate.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch), with nothing changed, if the
    /// checkpoint's receiver had other room.
    pub fn restore(
        &mut self,
        checkpoint: &Checkpoint,
    ) -> Result<(), universal_receiver::CapacityMismatch> {
        self.universal.restore(&checkpoint.universal)?;
        self.begin();
        let mut out = sink(&mut self.out, &mut self.refused_events);
        drain(&mut self.universal, &mut out);
        self.state = checkpoint.state;
        self.state
            .apply_roles(&self.config, &mut self.universal, &mut out);
        drop(out);
        self.grouped.clear();
        self.changes = Changes::default();
        self.all_changed = false;
        Ok(())
    }

    /// Releases note `id` by a rule of your own.
    ///
    /// See [`universal_receiver::Receiver::release`].
    pub fn release(&mut self, id: Id) {
        self.universal.release(id);
    }

    /// Ends the sound of note `id` at once by a rule of your own.
    ///
    /// See [`universal_receiver::Receiver::stop`].
    pub fn stop(&mut self, id: Id) {
        self.universal.stop(id);
    }

    /// Says that note `id` is fading out by a rule of your own.
    ///
    /// See [`universal_receiver::Receiver::stop_fading`].
    pub fn stop_fading(&mut self, id: Id) {
        self.universal.stop_fading(id);
    }

    /// Says that note `id` has gone silent, so the receiver forgets it.
    ///
    /// See [`universal_receiver::Receiver::end`]. A drum note that takes no Note Off is
    /// forgotten this way.
    pub fn end(&mut self, id: Id) {
        self.universal.end(id);
    }

    /// What the device's status starts each channel's controls at.
    #[cfg(feature = "mpe")]
    pub(crate) fn initial_values(&self) -> ChannelSettings {
        self.config.mode_of(self.state.status).initial_values
    }

    /// Makes `channel` play melody or drums, as your instrument decides.
    ///
    /// It does what a Program Change with bank 78H or 79H does on a
    /// [switchable channel](Level2::switchable_channels), but with no program, on any channel.
    /// No note is released and no controller reset. [`Changes::roles`] names it only when the
    /// role changes. A GM System message returns every channel to its starting role.
    pub fn set_role(&mut self, channel: MidiChannel, role: Role) {
        self.begin();
        if role != self.role(channel) {
            self.state.switch_role(
                &self.config,
                &mut self.universal,
                channel,
                role,
                &mut self.changes,
                &mut sink(&mut self.out, &mut self.refused_events),
            );
        }
    }

    /// Gives `channel` its Manager Channel, as
    /// [`universal_receiver::Receiver::set_manager`] does.
    pub fn set_manager(&mut self, channel: MidiChannel, manager: Option<MidiChannel>) {
        self.begin();
        self.universal.set_manager(channel, manager);
        drain(
            &mut self.universal,
            &mut sink(&mut self.out, &mut self.refused_events),
        );
    }

    /// Gives `channel` a Pitch Bend Sensitivity that no RPN 0 of its own set, as
    /// [`universal_receiver::Receiver::set_pitch_bend_sensitivity`] does.
    pub fn set_pitch_bend_sensitivity(
        &mut self,
        channel: MidiChannel,
        sensitivity: PitchBendSensitivity,
    ) {
        self.begin();
        self.universal
            .set_pitch_bend_sensitivity(channel, sensitivity);
        drain(
            &mut self.universal,
            &mut sink(&mut self.out, &mut self.refused_events),
        );
    }

    /// Makes `channel` play one note at a time (Mono) or many (Poly). A change of mode releases
    /// its notes, as a mode message does.
    ///
    /// A drum channel stays polyphonic. See [`universal_receiver::Receiver::set_mono`].
    pub fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        self.begin();
        self.state.set_mono(
            &mut self.universal,
            channel,
            mono,
            &mut sink(&mut self.out, &mut self.refused_events),
        );
    }

    /// Returns the controllers of `channel` to their starting values, as Reset All Controllers
    /// does.
    ///
    /// It leaves the pedals. An MPE zone does this to a Member Channel, whose pedals are the
    /// Manager Channel's. See [`universal_receiver::Receiver::reset_controllers`].
    pub fn reset_controllers(&mut self, channel: MidiChannel) {
        self.begin();
        self.universal.reset_controllers(channel);
        drain(
            &mut self.universal,
            &mut sink(&mut self.out, &mut self.refused_events),
        );
    }

    /// Stops every note of `channel` and returns it to what the device's status gives it.
    ///
    /// That covers its role, mode, program, pedals, controllers, routings and drum settings.
    /// Use it for a channel whose use changes, such as one that joins or leaves an MPE zone.
    /// See [`universal_receiver::Receiver::clear_channel`].
    pub fn clear_channel(&mut self, channel: MidiChannel) {
        self.begin();
        let mode = self.config.mode_of(self.state.status);
        let mut out = sink(&mut self.out, &mut self.refused_events);
        self.universal.clear_channel(channel);
        drain(&mut self.universal, &mut out);
        let role = if mode.rhythm_channels.contains(channel) {
            Role::Rhythm
        } else {
            Role::Melody
        };
        if role != self.state.role(channel) {
            self.state.switch_role(
                &self.config,
                &mut self.universal,
                channel,
                role,
                &mut self.changes,
                &mut out,
            );
        }
        self.universal.reset_channel(channel);
        drain(&mut self.universal, &mut out);
        self.state
            .set_mono(&mut self.universal, channel, mode.mono, &mut out);
    }

    /// [`receive_universal`](Self::receive_universal), and whether the message reset the
    /// device, which a layer answers by setting up its own channels again.
    #[cfg(feature = "mpe")]
    pub(crate) fn receive_universal_and_reset(
        &mut self,
        heard: Addressed,
    ) -> (Option<Addressed>, bool) {
        self.read_universal(heard)
    }

    /// Returns `item` of `channel` to what the channel started with.
    #[cfg(feature = "mpe")]
    pub(crate) fn return_item(
        &mut self,
        channel: MidiChannel,
        item: tutti_midi_receiver::ChannelItem,
    ) {
        self.begin();
        self.universal.return_item(channel, item);
        drain(
            &mut self.universal,
            &mut sink(&mut self.out, &mut self.refused_events),
        );
    }

    #[cfg(feature = "mpe")]
    pub(crate) fn copy_channel(&mut self, from: MidiChannel, channel: MidiChannel) {
        self.begin();
        self.universal.copy_channel(from, channel);
        drain(
            &mut self.universal,
            &mut sink(&mut self.out, &mut self.refused_events),
        );
    }

    /// Turns off every voice of every channel, drum channels too.
    ///
    /// A GM2 device does this when its input goes quiet for too long, which
    /// [`active_sensing::Monitor`](tutti_midi1::active_sensing::Monitor) detects (section 5.1).
    /// See [`universal_receiver::Receiver::turn_voices_off`]. It returns the pedals that came
    /// up.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_general_midi::receiver::{Config, Receiver};
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::MidiChannel;
    /// use tutti_ump::Group;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// use tutti_units::Semitones;
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// let notes = NonZeroUsize::new(16).unwrap();
    /// let config = Config::new(notes, Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let down = ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(MidiChannel::MIN, down, 1, |_| None);
    ///
    /// let lifted = receiver.turn_voices_off();
    /// assert!(lifted.damper.contains(MidiChannel::MIN) && lifted.sostenuto.is_empty());
    /// ```
    pub fn turn_voices_off(&mut self) -> LiftedPedals {
        self.begin();
        let lifted = self.universal.turn_voices_off();
        drain(
            &mut self.universal,
            &mut sink(&mut self.out, &mut self.refused_events),
        );
        lifted
    }

    /// Forgets every note, key and pedal position, and keeps everything else.
    pub fn forget_notes(&mut self) {
        self.universal.forget_notes();
        self.grouped.clear();
    }

    /// Returns to how [`new`](Self::new) left it.
    ///
    /// The Master settings of every ID go back to their defaults. Tuning programs and
    /// [`losses`](Self::losses) are kept. No message asks for this: GM System messages go
    /// through [`receive_universal`](Self::receive_universal).
    pub fn reset(&mut self) {
        self.begin();
        let mut out = sink(&mut self.out, &mut self.refused_events);
        self.state.reset_to(
            &self.config,
            &mut self.universal,
            Status::Initialized,
            &mut out,
        );
        drop(out);
        self.grouped.clear();
        self.universal.set_put_backs(PutBacks::default());
    }

    /// Counts a message of `kind` that a layer above read.
    #[cfg(feature = "mpe")]
    pub(crate) fn count_put_back(&mut self, kind: PutBack) {
        self.universal.count_put_back(kind);
    }

    /// Sets the put-backs, for a layer above that resets this receiver for a message.
    #[cfg(feature = "mpe")]
    pub(crate) fn set_put_backs(&mut self, put_backs: PutBacks) {
        self.universal.set_put_backs(put_backs);
    }

    /// Forgets what messages said, after a reset no message asked for.
    #[cfg(feature = "mpe")]
    pub(crate) fn forget_said(&mut self) {
        self.state.said = Said::default();
        self.universal.set_put_backs(PutBacks::default());
    }

    /// Returns whether `channel` plays melody or drums now.
    #[must_use]
    pub fn role(&self, channel: MidiChannel) -> Role {
        self.state.role(channel)
    }

    /// Returns the instrument that `channel` plays (sections 3.2 and 3.3.1).
    ///
    /// Every channel starts at program 0 of bank 79H/00H, a drum channel of bank 78H/00H. A GM
    /// System message and [`reset`](Self::reset) return it there.
    ///
    /// A Bank Select counts only with the Program Change that follows it, so CC 0 and CC 32
    /// alone change nothing. A Program Change with no bank keeps the LSB. The MSB is always the
    /// role's. The bank as it was sent is in the channel's settings.
    #[must_use]
    pub fn program(&self, channel: MidiChannel) -> Program {
        let (number, lsb) = selected(&self.universal, channel);
        Program {
            bank: Bank {
                msb: bank_msb(self.role(channel)),
                lsb,
            },
            number,
        }
    }

    /// Returns whether `channel` is a drum channel that ignores `message`.
    ///
    /// General MIDI 2 recommends this, and [`Level2::recommended_ignores`] turns it on. The
    /// messages are Modulation Depth, Portamento On/Off, the damper, Sostenuto and Soft pedals,
    /// the Sound Controllers, RPN 0, 1, 2 and 5, Pitch Bend and Channel Pressure. A pedal or
    /// switch at a value that lifts it is not ignored.
    ///
    /// [`receive`](Self::receive) already drops these. If your instrument applies a message
    /// without this receiver, ask here first.
    #[must_use]
    pub fn ignores(&self, channel: MidiChannel, message: &ChannelVoice) -> bool {
        self.state.ignores(&self.config, channel, message)
    }

    #[cfg(feature = "mpe")]
    pub(crate) fn set_last_received(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: U7,
    ) {
        self.universal.set_last_received(channel, controller, value);
    }

    /// Returns how far the MIDI 1.0 input has got with a multi-message setting.
    ///
    /// See [`universal_receiver::Receiver::parser_state`].
    #[must_use]
    pub fn parser_state(&self) -> ParserState {
        self.universal.parser_state()
    }

    /// Puts the MIDI 1.0 input back where `state` was read.
    ///
    /// See [`universal_receiver::Receiver::restore_parser_state`].
    pub fn restore_parser_state(&mut self, state: &ParserState) {
        self.universal.restore_parser_state(state);
    }

    /// Returns the receiver underneath, which keeps the tuning, Master settings, routes, key
    /// values, keys, pedals, controllers and every note's pitch.
    #[must_use]
    pub fn universal_receiver(&self) -> &universal_receiver::Receiver<Id> {
        &self.universal
    }

    /// Stores `table` as tuning program `program` of `bank`, without moving any sounding note.
    ///
    /// See [`universal_receiver::Receiver::set_table`].
    ///
    /// # Errors
    ///
    /// [`NoSuchTuning`] if there is no room for that bank or program.
    pub fn set_table(
        &mut self,
        bank: U7,
        program: U7,
        table: KeyTable,
    ) -> Result<(), NoSuchTuning> {
        self.universal.set_table(bank, program, table)
    }

    /// Puts every stored tuning program and name back to that of a new receiver, which
    /// [`reset`](Self::reset) keeps, and reports how the sounding notes move.
    ///
    /// See [`universal_receiver::Receiver::clear_tunings`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::U7;
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::{Capacity, KeyTable};
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// receiver.set_table(U7::MIN, U7::MIN, KeyTable::equal_temperament())?;
    /// receiver.clear_tunings();
    /// assert!(!receiver.universal_receiver().tuning().is_stored(U7::MIN, U7::MIN));
    /// # Ok::<(), tutti_universal_sysex::tuning::NoSuchTuning>(())
    /// ```
    pub fn clear_tunings(&mut self) {
        self.begin();
        self.universal.clear_tunings();
        let mut out = sink(&mut self.out, &mut self.refused_events);
        drain(&mut self.universal, &mut out);
    }

    /// Names tuning program `program` of `bank`.
    ///
    /// See [`universal_receiver::Receiver::set_name`].
    ///
    /// # Errors
    ///
    /// [`NoSuchTuning`] if there is no room for that bank or program.
    pub fn set_name(&mut self, bank: U7, program: U7, name: Name) -> Result<(), NoSuchTuning> {
        self.universal.set_name(bank, program, name)
    }

    /// Sets the app's Reset All Controllers lists of `channel`
    /// ([`universal_receiver::Receiver::set_reset_lists`]).
    ///
    /// # Errors
    ///
    /// The third list, if there are more than two.
    pub fn set_reset_lists(
        &mut self,
        channel: MidiChannel,
        lists: channel_voice::ResetLists,
    ) -> Result<(), &'static channel_voice::ResetList> {
        self.universal.set_reset_lists(channel, lists)
    }

    /// Returns how many things it could not keep, counted since it was built.
    ///
    /// See [`universal_receiver::Receiver::losses`].
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut losses = self.universal.losses();
        losses += self.refused_events;
        losses
    }
}
