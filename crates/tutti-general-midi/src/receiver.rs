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
//! reads each channel's messages and applies the tuning. This one adds:
//!
//! - which channels play drums, and the program each plays
//!   ([`role`](Receiver::role), [`program`](Receiver::program));
//! - what a drum channel ignores;
//! - what the GM System messages reset;
//! - the reverb and chorus settings ([`reverb`](Receiver::reverb), [`chorus`](Receiver::chorus));
//! - what pressure and one controller change
//!   ([`controller_destinations`](Receiver::controller_destinations));
//! - per-drum settings ([`key_controls`](Receiver::key_controls), [`key_pan`](Receiver::key_pan)).
//!
//! # Melody and Rhythm Channels
//!
//! A channel starts as the [`InitializedMode`] says. In General MIDI 2 only Channel 10 starts with
//! drums (sections 2.4 and 3.3.1).
//!
//! On a [switchable channel](Config::switchable_channels), by default 10 and 11, a Program Change
//! with bank 78H/xxH makes it a drum channel. Bank 79H/xxH makes it a melody channel (section
//! 3.3.1). An [`Event::Role`] says so.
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
//! 2.5). A Mono Mode On with M of 1 only stops all notes (section 3.5.6). The Legato Footswitch
//! does nothing.
//!
//! **Drums cut each other off.** A Note On mutes every sounding note of the channel in the same
//! group of the kit ([`percussion::exclusive_group`], section 2.8.1). You get an
//! [`Event::ChannelVoice`] with a [`Stop`](midi1::Event::Stop) before the new note starts. A note
//! keeps the group it was struck in, even after the kit changes.
//!
//! **No tuning moves its keys**: no key or Scale/Octave tuning and no Master Tuning (CA-025;
//! General MIDI 2 sections 4.2, 4.3 and 4.7).
//!
//! **Some messages are ignored** when [`Config::recommended_ignores`] is on, as it is by default.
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
//! A message routes a channel's Channel Pressure, or one of its Control Changes, to the effects of
//! section 4.6 ([`controller_destination_setting`](mod@controller_destination_setting)).
//!
//! Each message replaces what its input did before. A message for a Control Change also replaces
//! that of any other controller. A message for Polyphonic Key Pressure is ignored, since General
//! MIDI 2 does not require it. So is every message for a drum channel. System On returns all
//! channels to no routing. [`controller_destinations`](Receiver::controller_destinations) says
//! what a channel has, with where its controller is.
//!
//! **A routed controller does only what its message says** (section 4.6.2: the latest Controller
//! Destination Setting message is all it acts on). Its position is kept, but it stops doing its own
//! job. A routed Channel Volume leaves the volume where it was, and a routed damper keeps no note.
//!
//! The same holds for the finer half (CC 33 to 63) of a routed CC 1 to 31. It holds too for a
//! message with no effects, after which the controller does nothing. A pedal or switch at a value
//! that lifts it is still lifted.
//!
//! A message for another controller returns the old one to its default (section 4.6.2). That is the
//! value a channel starts with, applied to its own job again, so a pedal is lifted and Channel
//! Volume is 100. Channel Pressure's routing is left alone. Reset All Controllers keeps the
//! routings (section 3.5.2 lists no setting).
//!
//! **Pitch Control is applied here.** What pressure and the controller add, each its range times
//! its position, is the channel's [Pitch Control](channel_voice::Receiver::pitch_control). It is
//! part of every note's pitch. The specification gives no curve between zero and full, and this one
//! is even. Filter Cutoff, Amplitude and the LFO depths are up to your instrument.
//!
//! # Key-Based Instrument Control
//!
//! A message sets the Volume, Pan, Reverb Send and Chorus Send of one drum (section 4.8). The
//! setting stays until the channel gets another kit, changes between melody and drums, or System
//! On.
//!
//! A melody channel does not respond to it, as section 4.8 recommends. The Key-Based Instrument
//! Controllers are for drum channels alone. Drum channels do not respond to Controller Destination
//! Setting (section 4.6). [`key_pan`](Receiver::key_pan) is the pan a drum has: its kit's own
//! (Appendix B), until a message gives one.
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
//! GM System Off (section 4.9.3) returns it to the [`InitializedMode`]. A device with no such mode
//! is only General MIDI and ignores it.
//!
//! Each one is reported as one [`Event::Reset`]. You then mute every sound, the tails of released
//! notes too, without a click, within
//! [`RESET_DEADLINE`](crate::system_message::RESET_DEADLINE). The receiver's own state is already
//! reset when the call returns.
//!
//! # Capacity
//!
//! [`Receiver::new`] reserves all the memory, and nothing allocates after that. It keeps at least
//! [`POLYPHONY`] notes (section 2.2), or [`Config::notes`] if that is more.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::num::NonZeroUsize;

use tutti_midi_receiver::{self as channel_voice, NoteData, ParserState};
use tutti_midi_receiver::{ChannelItem, ChannelSettings, DataController, ItemSet};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::data_types::U28;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver::{self as midi1, BasicChannels, Overlap, SWITCH_CONTROLLERS};
use tutti_midi1::reset_all_controllers;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::midi2::{Bank, ChannelVoice, ControlValue};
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
use crate::key_based_instrument_control::Controls;
use crate::percussion::ExclusiveGroup;
use crate::system_message::Status;
use crate::{INITIAL_VALUES, POLYPHONY, chorus, master, percussion, reverb, slot_path};
use tutti_universal_sysex::controller_destination_setting::{ControlChange, Ranges, Routing};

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
/// # Examples
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_general_midi::receiver::Config;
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
    /// The channels that a Program Change with bank 78H or 79H switches between drums and melody.
    ///
    /// By default 10 and 11 (section 3.3.1). You may add others (section 2.4, optional).
    pub switchable_channels: Set<MidiChannel>,
    /// Whether drum channels also ignore what General MIDI 2 recommends they ignore.
    ///
    /// See [the module page](self).
    pub recommended_ignores: bool,
    /// The device's own settings, or `None` for a device that is only General MIDI.
    ///
    /// Such a device starts in [`InitializedMode::general_midi_2`] and ignores GM System Off
    /// (section 4.9.3).
    pub initialized_mode: Option<InitializedMode>,
    /// How far a full Per-Note Pitch Bend reaches, until RPN 00/07 says otherwise.
    pub per_note_bend_range: Semitones,
    /// How many tuning banks, and programs in each, it can store.
    pub tuning: Capacity,
    /// The device's own ID, which its replies carry.
    pub device: DeviceId,
    /// Whether MIDI 1.0 input changes NRPNs, SoundFont's among them
    /// ([`channel_voice::Config::reads_nrpn`](tutti_midi_receiver::Config::reads_nrpn)).
    pub reads_nrpn: bool,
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
    /// use tutti_general_midi::receiver::Config;
    /// use tutti_units::Semitones;
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// assert!(config.initialized_mode.is_none());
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
            switchable_channels: CHANNELS_10_AND_11,
            recommended_ignores: true,
            initialized_mode: None,
            per_note_bend_range,
            tuning,
            device: DeviceId::DEFAULT,
            reads_nrpn: false,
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

    /// Returns this configuration with `channels` switchable between drums and melody.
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
    /// # use tutti_midi_set::Set;
    /// # use tutti_midi1::MidiChannel;
    /// let config = config.with_switchable_channels(Set::default());
    /// assert!(!config.switchable_channels.contains(MidiChannel::new(10).unwrap()));
    /// ```
    #[must_use]
    pub const fn with_switchable_channels(mut self, channels: Set<MidiChannel>) -> Self {
        self.switchable_channels = channels;
        self
    }

    /// Returns this configuration with the recommended ignores on or off.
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
    /// assert!(!config.with_recommended_ignores(false).recommended_ignores);
    /// ```
    #[must_use]
    pub const fn with_recommended_ignores(mut self, ignores: bool) -> Self {
        self.recommended_ignores = ignores;
        self
    }

    /// Returns this configuration for a device with its own settings `mode`.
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
    /// use tutti_general_midi::receiver::InitializedMode;
    ///
    /// let config = config.with_initialized_mode(InitializedMode::general_midi_2());
    /// assert!(config.initialized_mode.is_some());
    /// ```
    #[must_use]
    pub const fn with_initialized_mode(mut self, mode: InitializedMode) -> Self {
        self.initialized_mode = Some(mode);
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
    /// ([`universal_receiver::Config::max_events`]), or one role and one pitch for every channel
    /// and one more pitch for a Pitch Control, whichever is larger.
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
    /// assert!(config.max_events() > 16);
    /// ```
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
        initial_values: ChannelSettings,
        mono: bool,
    ) -> universal_receiver::Config {
        let channel_notes = midi1::Config::new(self.kept_notes())
            .with_basic_channels(BasicChannels::Each { mono })
            .with_mono_overlap(self.mono_overlap)
            .with_sostenuto(self.sostenuto);
        let start = initial_values.with_per_note_pitch_bend_sensitivity(self.per_note_bend_range);
        let mut channel_voice = channel_voice::Config::new(channel_notes, start);
        channel_voice.reads_nrpn = self.reads_nrpn;
        universal_receiver::Config::new(channel_voice, self.tuning).with_device(self.device)
    }
}

/// Something you are asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// Start, move, release, retune or stop a note, or cut a channel's sounds.
    ChannelVoice(tutti_midi_receiver::Event<Id>),
    /// A channel changed between melody and drums, so its Program Changes pick from the other
    /// sounds.
    Role {
        /// The channel.
        channel: MidiChannel,
        /// Its new role.
        role: Role,
    },
    /// The device was reset by a GM System message, or by an MPE receiver's System Reset.
    /// A [`SoundOff`](tutti_midi_receiver::Event::SoundOff) for each channel comes before it.
    ///
    /// Mute every sound, tails too, without a click, within
    /// [`RESET_DEADLINE`](crate::system_message::RESET_DEADLINE). The receiver has already
    /// forgotten every note, pedal and controller, so read every channel's pitch and level again.
    Reset(Status),
}

/// What a channel message did.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Received<'a, Id> {
    /// The note that a Note On started or a Note Off ended, or `None` if it was about no note.
    pub note: Option<Id>,
    /// What to do, in order.
    pub events: &'a [Event<Id>],
    /// The channels whose values the message was read for.
    pub channels: Set<MidiChannel>,
    /// The items of those channels whose value it set or changed, to recompute only what they
    /// feed.
    pub changed: ItemSet,
    /// The channels where it gave a parameter a value, read with
    /// [`channel_voice::Receiver::parameter`](tutti_midi_receiver::Receiver::parameter).
    pub parameters: Set<MidiChannel>,
}

/// What a system message did.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Response<'a, Id> {
    /// What to do, in order.
    pub events: &'a [Event<Id>],
    /// The message to send back, or `None` when nothing is asked for.
    pub reply: Option<Addressed>,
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
/// [`ChannelSettings`], Sostenuto, which the
/// channel notes' chase tells, and Portamento Control, which is a note's source and no
/// position.
const fn is_chased_elsewhere(controller: u8) -> bool {
    matches!(
        controller,
        1 | 5 | 7 | 10 | 11 | 66 | 70..=79 | 84 | 91 | 93
    )
}

/// Each controller's position on a Channel nothing was told, given its `initial` values.
fn initial_positions(initial: ChannelSettings) -> Positions {
    let mut positions = [ControlValue::MIN; ROUTABLE as usize];
    for (controller, position) in positions.iter_mut().enumerate() {
        let told = |number| {
            ControllerNumber::new(number).map_or(ControlValue::MIN, |controller| {
                let value = initial
                    .last_told(controller)
                    .unwrap_or_else(|| initial.controller(controller));
                value.to_u7().into()
            })
        };
        *position = match controller {
            7 => told(7),
            // Balance: 64 is equal balance (MIDI 1.0 Detailed Specification p.13).
            8 => ControlValue::CENTER,
            10 => told(10),
            11 => told(11),
            70..=79 => ControlValue::CENTER,
            91 => told(91),
            93 => told(93),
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

/// A saved copy of what a [`Receiver`] has been told, to go back to later.
///
/// [`checkpoint`](Receiver::checkpoint) takes one and [`restore`](Receiver::restore) uses it. It
/// keeps what lasts beyond the notes: the universal receiver's
/// [`Checkpoint`](universal_receiver::Checkpoint), the device's status, each channel's role,
/// program and Bank Select, routings and controller positions, the settings of single drums, and
/// the reverb and chorus. Its size is fixed by the receiver's tuning capacity. The drum settings
/// are on the heap, so it is not `Copy`.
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

/// A General MIDI 2 device's memory of 16 channels and their notes.
///
/// `Id` is your own name for a note, which you give with each Note On and get back in every event
/// about it. See [the module page](self) for the rules it follows.
///
/// # Examples
///
/// A note starts and then stops:
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_general_midi::receiver::{Config, Receiver};
/// use tutti_midi1::MidiChannel;
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_ump::Group;
/// use tutti_ump::midi2::{Attribute, ChannelVoice, Velocity};
/// use tutti_units::Semitones;
/// use tutti_universal_sysex::tuning::Capacity;
///
/// let config = Config::new(
///     NonZeroUsize::new(64).unwrap(),
///     Semitones::new(48.0),
///     Capacity::DEFAULT,
/// );
/// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
/// let piano = MidiChannel::new(0).unwrap();
/// let key = NoteNumber::new(60).unwrap();
///
/// let on = ChannelVoice::NoteOn {
///     note: key,
///     velocity: Velocity::new(0x8000),
///     attribute: Attribute::NoAttributeData,
/// };
/// assert_eq!(receiver.receive(piano, on, 1, |_| None).note, Some(1));
///
/// let off = ChannelVoice::NoteOff {
///     note: key,
///     velocity: Velocity::new(0),
///     attribute: Attribute::NoAttributeData,
/// };
/// assert_eq!(receiver.receive(piano, off, 2, |_| None).note, Some(1));
/// ```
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
    /// Returns a copy with the same room, so that no later message allocates.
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
    /// Returns the most packets [`chase`](Self::chase) writes for a receiver with room for
    /// `tuning`.
    ///
    /// It counts the channel receiver's own packets, a tuning dump of every program and the sixteen
    /// Scale/Octave Tuning messages there can be. It adds two Program Changes per channel, one
    /// packet for a GM System message, seven for the reverb and chorus and six for the Master
    /// settings. Per channel it adds two routings, the positions of the routable controllers and a
    /// setting for every drum key.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::receiver::Receiver;
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// assert!(Receiver::<u32>::chase_messages(Capacity::DEFAULT) > 0);
    /// ```
    #[must_use]
    pub const fn chase_messages(tuning: Capacity) -> usize {
        let notes = midi1::Config::new(NonZeroUsize::MIN);
        channel_voice::Config::new(notes, ChannelSettings::DEFAULT).chase_messages()
            + tuning::programs(tuning) * tuning::DUMP_PACKETS
            + CHANNELS * tuning::OCTAVE_PACKETS
            + 2 * CHANNELS
            + 1
            + EFFECT_PACKETS
            + MASTER_PACKETS
            + CHANNELS * (ROUTE_PACKETS + ROUTABLE as usize + KEYS * KEY_PACKETS)
    }

    /// Creates a receiver of `group`'s channels, in its starting settings.
    ///
    /// This is the only method that allocates.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::channel::Role;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::MidiChannel;
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert_eq!(receiver.role(MidiChannel::new(9).unwrap()), Role::Rhythm);
    /// ```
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

    /// Returns the choices it was built with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
    }

    /// Turns a MIDI 1.0 message of `channel` into MIDI 2.0, ready for [`receive`](Self::receive).
    ///
    /// A Bank Select is kept until the next Program Change, and comes with it. A Control Change
    /// that the channel routes is read as itself, and so is a Data Entry. See
    /// [`channel_voice::Receiver::translate`](tutti_midi_receiver::Receiver::translate).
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

    /// Reads one channel message, and says what to do.
    ///
    /// A Note On starts the note `id`. The `choose` closure is that of
    /// [`universal_receiver::Receiver::receive`]. General MIDI's rules apply (see [the module
    /// page](self)).
    ///
    /// # Examples
    ///
    /// Channel 1 takes a Program Change:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_ump::midi2::ChannelVoice;
    ///
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// let change = ChannelVoice::ProgramChange { program: U7::new(5).unwrap(), bank: None };
    /// receiver.receive(piano, change, 1, |_| None);
    /// assert_eq!(receiver.program(piano).number.get(), 5);
    /// ```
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
                channels: Set::EMPTY,
                changed: ItemSet::EMPTY,
                parameters: Set::EMPTY,
            };
        };
        if let ChannelVoice::ProgramChange { program, bank } = message {
            self.program_change(channel, program, bank);
        }
        if let ChannelVoice::ControlChange { controller, value } = message {
            self.track_controller_position(channel, controller, value);
            // Section 4.6.2: it controls its destinations alone. A switch going off still lifts
            // what it put down before it was routed.
            let lifts = SWITCH_CONTROLLERS.contains(&controller) && !value.to_u7().is_on();
            if self.is_routed(channel, controller) && !lifts {
                self.apply_pitch_control(channel);
                // The base receiver does not see it: the controller is all that changed.
                let changed = DataController::new(controller).map(ChannelItem::Controller);
                return Received {
                    note: None,
                    events: &self.out,
                    channels: Set::from([channel]),
                    changed: changed.into_iter().collect(),
                    parameters: Set::EMPTY,
                };
            }
        }
        let notes = self.universal.channel_voice_receiver().channel_notes();
        let was_down = notes.is_damper_down(channel);
        // What was changed before this message is not part of what it did.
        self.universal.take_changes();
        let note = self.universal.receive(channel, message, id, choose);
        let changes = self.universal.take_changes().base;
        let (channels, changed, parameters) = (changes.channels, changes.items, changes.parameters);
        self.take_events();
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
                self.universal.recapture(channel);
                self.take_events();
            }
            _ => {}
        }
        self.apply_pitch_control(channel);
        Received {
            note,
            events: &self.out,
            channels,
            changed,
            parameters,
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
    /// default (section 4.6.2, on a replaced controller).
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
        if let Some(data) = DataController::new(controller) {
            self.universal
                .return_item(channel, ChannelItem::Controller(data), &initial);
            self.take_events();
        }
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
            self.universal.set_pitch_control(channel, pitch);
            self.take_events();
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
                let stop = tutti_midi_receiver::Event::Note(midi1::Event::Stop(old));
                self.out.push(Event::ChannelVoice(stop));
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

    /// Reads one system message for this device, as a [`universal::Reader`] returns it.
    ///
    /// A GM System message resets the device (see [the module page](self)). Every other message
    /// goes to [`universal_receiver::Receiver::receive_universal`].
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
    /// use tutti_general_midi::receiver::Event;
    /// use tutti_general_midi::system_message::Status;
    /// use tutti_universal_sysex::universal::NonRealTime;
    /// use tutti_universal_sysex::{Addressed, Recipient, Universal, gm};
    ///
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let system_on = Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::NonRealTime(NonRealTime::GeneralMidi(gm::Mode::Level2SystemOn)),
    /// };
    /// let response = receiver.receive_universal(system_on);
    /// // Every channel's sounds are cut, then the reset is said.
    /// assert_eq!(response.events.len(), 17);
    /// assert_eq!(response.events.last(), Some(&Event::Reset(Status::Level2)));
    /// ```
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
                self.take_events();
                // No tuning is kept, so no pitch moves.
                self.universal.set_master(kept);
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
            reply = self.universal.receive_universal(heard);
            self.take_events();
        }
        Response {
            events: &self.out,
            reply,
        }
    }

    /// Returns the reverb's settings (section 4.4).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::reverb::Parameters;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert_eq!(receiver.reverb(), Parameters::default());
    /// ```
    #[must_use]
    pub fn reverb(&self) -> reverb::Parameters {
        self.reverb
    }

    /// Returns the chorus's settings (section 4.5).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::chorus::Parameters;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert_eq!(receiver.chorus(), Parameters::default());
    /// ```
    #[must_use]
    pub fn chorus(&self) -> chorus::Parameters {
        self.chorus
    }

    /// Returns what pressure and one controller change on `channel` (section 4.6).
    ///
    /// It is nothing on a drum channel that does not respond to the setting.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::controller_destination_setting::Routing;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::MidiChannel;
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let channel = MidiChannel::new(0).unwrap();
    /// assert_eq!(receiver.controller_destinations(channel), Routing::default());
    /// ```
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

    /// Returns what has been set for drum `key` of `channel` (section 4.8).
    ///
    /// A melody channel that does not respond to the setting reports the starting settings.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::key_based_instrument_control::Controls;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::MidiChannel;
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let drums = MidiChannel::new(9).unwrap();
    /// assert_eq!(receiver.key_controls(drums, NoteNumber::new(36).unwrap()), Controls::PRESET);
    /// ```
    #[must_use]
    pub fn key_controls(&self, channel: MidiChannel, key: NoteNumber) -> Controls {
        if self.is_keyed(channel) {
            self.keys[channel.index()][usize::from(key.get())]
        } else {
            Controls::PRESET
        }
    }

    /// Returns where drum `key` of `channel` sits between left and right.
    ///
    /// A message's pan wins over the kit's own ([`percussion::preset_pan`]). It is `None` on a
    /// melody channel, and for a key that sounds nothing and was given no pan.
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
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let hi_hat = NoteNumber::new(42).unwrap();
    /// assert_eq!(receiver.key_pan(MidiChannel::new(9).unwrap(), hi_hat).map(U7::get), Some(84));
    /// assert_eq!(receiver.key_pan(MidiChannel::new(0).unwrap(), hi_hat), None);
    /// ```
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

    /// Copies what the receiver has been told, to [`restore`](Self::restore) later. It allocates.
    ///
    /// A system message split over several packets is the [`universal::Reader`]'s to keep
    /// ([`is_receiving`](universal::Reader::is_receiving)). Take no checkpoint while one is part
    /// way.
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
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_ump::midi2::ChannelVoice;
    ///
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// let saved = receiver.checkpoint();
    /// let change = ChannelVoice::ProgramChange { program: U7::new(5).unwrap(), bank: None };
    /// receiver.receive(piano, change, 1, |_| None);
    /// receiver.restore(&saved).unwrap();
    /// assert_eq!(receiver.program(piano).number.get(), 0);
    /// ```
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

    /// Stops every note and returns to how things were when `checkpoint` was taken.
    ///
    /// Use it to jump to another place in what is played. The receiver must be built with the same
    /// [`Config`]. Each event is a [`Stop`](tutti_midi1::receiver::Event::Stop). None says what
    /// moved, so read each channel's role, pitch and controllers again. [`losses`](Self::losses)
    /// stay. It does not allocate.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch), with nothing changed, if the
    /// checkpoint's receiver had room for a different number of tuning programs.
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
        self.universal.restore(universal)?;
        self.out.clear();
        self.take_events();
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

    /// Releases note `id` by a rule of your own.
    ///
    /// See [`universal_receiver::Receiver::release`].
    ///
    /// # Examples
    ///
    /// See the example on [`end`](Self::end).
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
    ///
    /// # Examples
    ///
    /// See the example on [`end`](Self::end).
    pub fn stop_fading(&mut self, id: Id) {
        self.universal.stop_fading(id);
    }

    /// Says that note `id` has gone silent, so the receiver forgets it.
    ///
    /// See [`universal_receiver::Receiver::end`]. A drum note that takes no Note Off is forgotten
    /// this way.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// let on = ChannelVoice::NoteOn {
    ///     note: NoteNumber::new(60).unwrap(),
    ///     velocity: Velocity::new(0x8000),
    ///     attribute: Attribute::NoAttributeData,
    /// };
    /// receiver.receive(piano, on, 1, |_| None);
    /// receiver.release(1);
    /// receiver.end(1);
    /// assert!(receiver.turn_voices_off().is_empty());
    /// ```
    pub fn end(&mut self, id: Id) {
        self.universal.end(id);
    }

    /// Makes `channel` play melody or drums, as your instrument decides.
    ///
    /// It does what a Program Change with bank 78H or 79H does on a
    /// [switchable channel](Config::switchable_channels), but with no program, on any channel. No
    /// note is released and no controller reset. You get an [`Event::Role`] only when the role
    /// changes. A GM System message returns every channel to its starting role.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::channel::Role;
    /// use tutti_general_midi::receiver::Event;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::MidiChannel;
    ///
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let channel = MidiChannel::new(3).unwrap();
    /// let expected = Event::Role { channel, role: Role::Rhythm };
    /// assert_eq!(receiver.set_role(channel, Role::Rhythm), [expected]);
    /// assert!(receiver.set_role(channel, Role::Rhythm).is_empty());
    /// ```
    pub fn set_role(&mut self, channel: MidiChannel, role: Role) -> &[Event<Id>] {
        self.out.clear();
        if role != self.role(channel) {
            self.switch_role(channel, role);
            self.keys[channel.index()] = [Controls::PRESET; KEYS];
        }
        &self.out
    }

    /// Makes `channel` play one note at a time (Mono) or many (Poly), without stopping notes.
    ///
    /// A drum channel stays polyphonic. See [`universal_receiver::Receiver::set_mono`].
    ///
    /// # Examples
    ///
    /// In Mono a second note takes over from the first, so only one sounds:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// # let note = |key: u8| ChannelVoice::NoteOn { note: NoteNumber::new(key).unwrap(), velocity: Velocity::new(0x8000), attribute: Attribute::NoAttributeData };
    ///
    /// receiver.set_mono(piano, true);
    /// receiver.receive(piano, note(60), 1, |_| None);
    /// receiver.receive(piano, note(64), 2, |_| None);
    /// assert_eq!(receiver.turn_voices_off().len(), 1);
    /// ```
    pub fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        let mono = mono && !self.rhythm.contains(channel);
        self.universal.set_mono(channel, mono);
    }

    /// Returns the controllers of `channel` to their starting values, as Reset All Controllers
    /// does.
    ///
    /// It leaves the pedals. An MPE zone does this to a Member Channel, whose pedals are the
    /// Manager Channel's. See [`universal_receiver::Receiver::reset_controllers`].
    ///
    /// # Examples
    ///
    /// A pitch wheel that was moved returns to the middle:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// # let note = |key: u8| ChannelVoice::NoteOn { note: NoteNumber::new(key).unwrap(), velocity: Velocity::new(0x8000), attribute: Attribute::NoAttributeData };
    ///
    /// receiver.receive(piano, note(60), 1, |_| None);
    /// receiver.receive(piano, ChannelVoice::PitchBend(BendValue::MAX), 2, |_| None);
    /// assert!(!receiver.reset_controllers(piano).is_empty());
    /// ```
    pub fn reset_controllers(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.out.clear();
        let all = ControllerNumber::RESET_ALL_CONTROLLERS;
        // The pedals and switches stay where they are, as they stay down.
        let switches = usize::from(ControllerNumber::DAMPER_PEDAL.get())
            ..=usize::from(ControllerNumber::HOLD_2.get());
        let before = self.positions[channel.index()];
        self.track_controller_position(channel, all, ControlValue::MIN);
        self.positions[channel.index()][switches.clone()].copy_from_slice(&before[switches]);
        self.universal.reset_controllers(channel);
        self.take_events();
        self.apply_pitch_control(channel);
        &self.out
    }

    /// Stops every note of `channel` and returns it to what the device's status gives it.
    ///
    /// That covers its role, mode, program, pedals, controllers, routings and drum settings. Use it
    /// for a channel whose use changes, such as one that joins or leaves an MPE zone. See
    /// [`universal_receiver::Receiver::clear_channel`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// let on = ChannelVoice::NoteOn {
    ///     note: NoteNumber::new(60).unwrap(),
    ///     velocity: Velocity::new(0x8000),
    ///     attribute: Attribute::NoAttributeData,
    /// };
    /// receiver.receive(piano, on, 1, |_| None);
    /// assert!(!receiver.clear_channel(piano).is_empty());
    /// ```
    pub fn clear_channel(&mut self, channel: MidiChannel) -> &[Event<Id>] {
        self.out.clear();
        let mode = self.mode_of(self.status);
        self.universal.clear_channel(channel);
        self.take_events();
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
        self.universal.reset_channel(channel, &mode.initial_values);
        self.take_events();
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
        self.universal.copy_channel(from, channel);
        self.take_events();
        self.programs[channel.index()] = self.programs[from.index()];
        self.routes[channel.index()] = self.routes[from.index()];
        self.positions[channel.index()] = self.positions[from.index()];
        self.apply_pitch_control(channel);
        &self.out
    }

    /// Returns the numbered setting (RPN) that the MIDI 1.0 input of `channel` has selected.
    ///
    /// See [`universal_receiver::Receiver::selected_registered`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// # let note = |key: u8| ChannelVoice::NoteOn { note: NoteNumber::new(key).unwrap(), velocity: Velocity::new(0x8000), attribute: Attribute::NoAttributeData };
    ///
    /// assert_eq!(receiver.selected_registered(piano), None);
    /// ```
    #[must_use]
    pub fn selected_registered(&self, channel: MidiChannel) -> Option<Rpn> {
        self.universal.selected_registered(channel)
    }

    /// Turns off every voice of every channel, drum channels too.
    ///
    /// A GM2 device does this when its input goes quiet for too long, which
    /// [`active_sensing::Monitor`](tutti_midi1::active_sensing::Monitor) detects (section 5.1). See
    /// [`universal_receiver::Receiver::turn_voices_off`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// let on = ChannelVoice::NoteOn {
    ///     note: NoteNumber::new(60).unwrap(),
    ///     velocity: Velocity::new(0x8000),
    ///     attribute: Attribute::NoAttributeData,
    /// };
    /// receiver.receive(piano, on, 1, |_| None);
    /// assert!(!receiver.turn_voices_off().is_empty());
    /// ```
    pub fn turn_voices_off(&mut self) -> &[Event<Id>] {
        self.out.clear();
        self.universal.turn_voices_off();
        self.take_events();
        &self.out
    }

    /// Forgets every note, key and pedal position, and keeps everything else.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// let on = ChannelVoice::NoteOn {
    ///     note: NoteNumber::new(60).unwrap(),
    ///     velocity: Velocity::new(0x8000),
    ///     attribute: Attribute::NoAttributeData,
    /// };
    /// receiver.receive(piano, on, 1, |_| None);
    /// receiver.forget_notes();
    /// assert!(receiver.turn_voices_off().is_empty());
    /// ```
    pub fn forget_notes(&mut self) {
        self.universal.forget_notes();
    }

    /// Returns to how [`new`](Self::new) left it.
    ///
    /// The Master settings of every ID go back to their defaults. Tuning programs and
    /// [`losses`](Self::losses) are kept. No message asks for this: GM System messages go through
    /// [`receive_universal`](Self::receive_universal).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::channel::Role;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::MidiChannel;
    ///
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let channel = MidiChannel::new(3).unwrap();
    /// receiver.set_role(channel, Role::Rhythm);
    /// receiver.reset();
    /// assert_eq!(receiver.role(channel), Role::Melody);
    /// ```
    pub fn reset(&mut self) -> &[Event<Id>] {
        self.out.clear();
        self.universal.reset();
        self.take_events();
        self.enter(Status::Initialized);
        &self.out
    }

    /// Returns whether `channel` plays melody or drums now.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::channel::Role;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::MidiChannel;
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert_eq!(receiver.role(MidiChannel::new(0).unwrap()), Role::Melody);
    /// ```
    #[must_use]
    pub fn role(&self, channel: MidiChannel) -> Role {
        if self.rhythm.contains(channel) {
            Role::Rhythm
        } else {
            Role::Melody
        }
    }

    /// Returns the instrument that `channel` plays (sections 3.2 and 3.3.1).
    ///
    /// Every channel starts at program 0 of bank 79H/00H, a drum channel of bank 78H/00H. A GM
    /// System message and [`reset`](Self::reset) return it there.
    ///
    /// A Bank Select counts only with the Program Change that follows it, so CC 0 and CC 32 alone
    /// change nothing. A Program Change with no bank keeps the LSB. The MSB is always the role's:
    ///
    /// - A bank that is neither 78H nor 79H gives its LSB within the role's set.
    /// - So does 78H on a melody channel that cannot switch.
    /// - 79H on such a drum channel changes neither the kit nor the LSB.
    ///
    /// [`set_role`](Self::set_role) keeps the program number and LSB, now of the other set.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::channel::PERCUSSION_BANK;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// use tutti_midi1::MidiChannel;
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert_eq!(receiver.program(MidiChannel::new(9).unwrap()).bank.msb, PERCUSSION_BANK);
    /// ```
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

    /// Returns whether `channel` is a drum channel that ignores `message`.
    ///
    /// General MIDI 2 recommends this, and [`Config::recommended_ignores`] turns it on. The
    /// messages are Modulation Depth, Portamento On/Off, the damper, Sostenuto and Soft pedals, the
    /// Sound Controllers, RPN 0, 1, 2 and 5, Pitch Bend and Channel Pressure. A pedal or switch at
    /// a value that lifts it is not ignored.
    ///
    /// [`receive`](Self::receive) already drops these. If your instrument applies a message without
    /// this receiver, ask here first.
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
    /// use tutti_midi1::MidiChannel;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let wheel = ChannelVoice::ControlChange {
    ///     controller: ControllerNumber::MODULATION_WHEEL,
    ///     value: ControlValue::MAX,
    /// };
    /// assert!(receiver.ignores(MidiChannel::new(9).unwrap(), &wheel));
    /// assert!(!receiver.ignores(MidiChannel::new(0).unwrap(), &wheel));
    /// ```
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
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// # let note = |key: u8| ChannelVoice::NoteOn { note: NoteNumber::new(key).unwrap(), velocity: Velocity::new(0x8000), attribute: Attribute::NoAttributeData };
    ///
    /// let state = receiver.parser_state();
    /// receiver.restore_parser_state(&state);
    /// ```
    pub fn restore_parser_state(&mut self, state: &ParserState) {
        self.universal.restore_parser_state(state);
    }

    /// Returns the receiver underneath, which keeps the tuning, Master settings, keys, pedals,
    /// controllers and every note's pitch.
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

    /// Names tuning program `program` of `bank`.
    ///
    /// See [`universal_receiver::Receiver::set_name`].
    ///
    /// # Errors
    ///
    /// [`NoSuchTuning`] if there is no room for that bank or program.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::tuning::Name;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// # let note = |key: u8| ChannelVoice::NoteOn { note: NoteNumber::new(key).unwrap(), velocity: Velocity::new(0x8000), attribute: Attribute::NoAttributeData };
    ///
    /// let name = Name::new([U7::new(b'A').unwrap(); 16]);
    /// receiver.set_name(U7::MIN, U7::MIN, name).unwrap();
    /// ```
    pub fn set_name(&mut self, bank: U7, program: U7, name: Name) -> Result<(), NoSuchTuning> {
        self.universal.set_name(bank, program, name)
    }

    /// Writes the messages that bring a fresh receiver with the same configuration up to date.
    ///
    /// This carries each channel's role, drum kit and mode, and what
    /// [`channel_voice::Receiver::chase`](tutti_midi_receiver::Receiver::chase) carries. It writes
    /// at most [`chase_messages`](Self::chase_messages) packets.
    ///
    /// Feed the new receiver every packet in order. Give it a channel message through
    /// [`receive`](Self::receive), and a system packet through a [`universal::Reader`] to
    /// [`receive_universal`](Self::receive_universal). The packets come in four parts.
    ///
    /// 1. Device settings:
    ///    - A tuning dump of each program that is not in plain equal temperament with a blank name,
    ///      or the Single Note Tuning Change of its keys where that is shorter. These are
    ///      non-real-time, so they move no sounding note. 4 to 68 packets a program.
    ///    - If a GM1 or GM2 System On is the last thing read (no System Off or
    ///      [`reset`](Self::reset) since), that System On, to all devices. It alone gives a channel
    ///      that cannot switch its role, and it sets the baseline that the rest is compared with
    ///      (section 4.9). The new receiver reports its [`Event::Reset`].
    ///    - System Off only when channels play equal temperament where program 0 of bank 0 holds
    ///      another tuning, since no other message says so. That program goes after the System
    ///      message when no channel does, because storing into it ends that equal temperament.
    ///    - For each effect not as it starts, the Global Parameter Control to all devices: its type
    ///      if not the first one, and each setting that is not the type's.
    ///    - Each Master Volume, Balance and Tuning not at its default, to the ID it was set on.
    ///      They belong to the device, and no channel message carries them.
    ///    - Each channel's Scale/Octave Tuning, with channels of one tuning in one message.
    /// 2. A Program Change with bank 79H for each switchable channel that the new receiver has as a
    ///    drum channel by then, but that is melody here or has been told something.
    /// 3. What the channels have been told, mode first. Then the program of each other melody
    ///    channel that has one, each channel's routings, the positions of routable controllers not
    ///    yet carried, and last a setting for each drum key that was changed.
    /// 4. A Program Change with bank 78H for each drum channel here whose role or kit the new
    ///    receiver does not have by then.
    ///
    /// Parts 2 to 4 are in that order because a drum channel ignores some messages. The new
    /// receiver acts on a Mono Mode On, the wheel or a pedal only while that channel is melody
    /// there.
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
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let mut packets = 0;
    /// receiver.chase(|_| packets += 1);
    /// assert!(packets <= Receiver::<u32>::chase_messages(Capacity::DEFAULT));
    /// ```
    pub fn chase(&self, mut emit: impl FnMut(Ump)) {
        self.chase_sections(true, &mut emit);
    }

    /// Returns the pieces of the [`chase`](Self::chase), to write it over several calls.
    ///
    /// [`chase_piece`](Self::chase_piece) of each, in order, writes the same packets as `chase`, as
    /// long as the receiver is told nothing in between.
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
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let mut whole = Vec::new();
    /// receiver.chase(|packet| whole.push(packet));
    /// let mut parts = Vec::new();
    /// for piece in receiver.chase_pieces() {
    ///     receiver.chase_piece(piece, |packet| parts.push(packet));
    /// }
    /// assert_eq!(parts, whole);
    /// ```
    #[must_use]
    pub fn chase_pieces(&self) -> Pieces {
        Pieces::chase(self.universal.tuning().capacity(), self.stores_first())
    }

    /// Writes one `piece` of the chase.
    ///
    /// A [`Piece::Tuning`] writes that program's tuning, at most 68 packets, and nothing if a fresh
    /// receiver already has it so. A player that sends some programs late, those no channel has
    /// chosen, asks for each on its own. The other pieces are written whole.
    ///
    /// # Examples
    ///
    /// See the example on [`chase_pieces`](Self::chase_pieces).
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
        lower.chase_from(&start.initial_values, mono, |ump| {
            if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode()
                && !matches!(voice, ChannelVoice::ProgramChange { .. })
            {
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
        let unmoved = start.initial_values;
        lower.chase_from(&start.initial_values, mono, |ump| {
            emit(match ump.decode() {
                // The programs are chased here, with what each did to its channel.
                Ok(Message::Midi2ChannelVoice(_, ChannelVoice::ProgramChange { .. })) => return,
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

    /// Returns how many things it could not keep, counted since it was built.
    ///
    /// See [`universal_receiver::Receiver::losses`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Losses;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert_eq!(receiver.losses(), Losses::default());
    /// ```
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
        let unmoved = self.mode_of(self.status).initial_values;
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
        fresh: &ChannelSettings,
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
        fresh: &ChannelSettings,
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
    pub(crate) fn initial_values(&self) -> ChannelSettings {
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
        self.chase_positions(channel, |_| false, emit);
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
    pub(crate) fn chase_positions(
        &self,
        channel: MidiChannel,
        written: impl Fn(ControllerNumber) -> bool,
        emit: &mut impl FnMut(Ump),
    ) {
        let route = &self.routes[channel.index()];
        let address = Address {
            group: self.group,
            channel,
        };
        let fresh = self.fresh_positions();
        // The routed controller's position, which after its message is a position alone,
        // whatever its own job was left at.
        // A successor's routed controller is already at its start where nothing told this one,
        // it has not moved and nothing has `written` it; writing it would tell the successor a
        // number this was not.
        let settings = self.universal.channel_voice_receiver().channel(channel);
        let routed = route.control_change.and_then(|(controller, _)| {
            let number = controller.get();
            let position = *self.positions[channel.index()].get(usize::from(number))?;
            let controller = ControllerNumber::new(number)?;
            let at_start = fresh.get(usize::from(number)) == Some(&position);
            (settings.last_told(controller).is_some() || !at_start || written(controller))
                .then_some((controller, position))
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
        let mut mode = match status {
            Status::Initialized => self.config.mode(),
            Status::Level1 | Status::Level2 => InitializedMode::general_midi_2(),
        };
        mode.initial_values = mode
            .initial_values
            .with_per_note_pitch_bend_sensitivity(self.config.per_note_bend_range);
        mode
    }

    /// Moves the universal receiver's events to this list.
    fn take_events(&mut self) {
        while let Some(event) = self.universal.next_event() {
            self.out.push(Event::ChannelVoice(event));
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
                self.universal.reset_channel(channel, &mode.initial_values);
                self.take_events();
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
        self.universal.set_tuned_channels(melody.collect());
        self.take_events();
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
