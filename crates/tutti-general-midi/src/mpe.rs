//! A General MIDI 2 device that also takes MPE: each note can bend and be pressed on its own.
//!
//! *MPE* (MIDI Polyphonic Expression) is a way for a controller to give each note its own channel,
//! so that one finger can bend one note of a chord. A group of channels used this way is a *zone*.
//! One channel of it, the *Manager Channel*, carries what is common to all notes. The others, the
//! *Member Channels*, carry one note each. The specification is M1-100, and the MPE Profile is
//! M2-120.
//!
//! [`Receiver`] is [`crate::receiver::Receiver`] with the zones over it. The layer keeps which
//! channels make a zone, gives each its Manager Channel, and says which channels of the receiver
//! below a message is read on. Every note, pedal and value is the receiver's below, so a note of a
//! zone is read as any other note. Its pitch, pressure and third dimension are those of its two
//! channels
//! ([`channel_voice::Receiver::set_manager`](tutti_midi_receiver::Receiver::set_manager)). A
//! *third dimension* is one more knob for each note, such as how far up the key a finger is.
//!
//! # Examples
//!
//! Set up a zone of 7 Member Channels, then bend one note:
//!
//! ```
//! use core::num::NonZeroUsize;
//! use tutti_general_midi::mpe::Receiver;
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
//! receiver.receive(member, ChannelVoice::PitchBend(BendValue::MAX), 2, |_| None);
//! while let Some(event) = receiver.next_event() {
//!     // Start, move, release and stop your voices as these say.
//! }
//! let notes = receiver.general_midi().universal_receiver().channel_voice_receiver();
//! assert_eq!(notes.pitch(1), Some(Semitones::new(108.0)));
//! ```
//!
//! # MPE without General MIDI
//!
//! An instrument that takes MPE and is not a General MIDI device has a mode of its own and no
//! other ([`Modes::Own`](crate::receiver::Modes::Own)), so it reads no GM System message:
//!
//! ```
//! # use core::num::NonZeroUsize;
//! # use tutti_general_midi::mpe::Receiver;
//! # use tutti_ump::Group;
//! # use tutti_units::Semitones;
//! # use tutti_universal_sysex::tuning::Capacity;
//! use tutti_general_midi::receiver::{Config, InitializedMode, Modes};
//!
//! # let notes = NonZeroUsize::new(64).unwrap();
//! let config = Config::new(notes, Semitones::new(48.0), Capacity::DEFAULT)
//!     .with_modes(Modes::Own(InitializedMode::PLAIN));
//! let receiver = Receiver::<u32>::new(Group::MIN, config);
//! ```
//!
//! # What to give it, and what it says
//!
//! Give it what the General MIDI 2 receiver is given: [`receive`](Receiver::receive), with MIDI 1.0
//! messages through [`translate`](Receiver::translate), and
//! [`receive_universal`](Receiver::receive_universal). Also give it the zones that an MPE Profile
//! enabled, with [`set_layout`](Receiver::set_layout). An MPE Configuration Message sets them by
//! itself. A channel in no zone behaves as without this module.
//!
//! Then take its events with [`next_event`](Receiver::next_event) and what it changed with
//! [`take_changes`](Receiver::take_changes), as from the receiver below. Read notes, programs and
//! settings through [`general_midi`](Receiver::general_midi).
//!
//! # A note of a zone
//!
//! **It starts, stays and stops like any note.** The damper, Sostenuto, re-damper, All Notes Off,
//! All Sound Off, drum groups and Active Sensing are the General MIDI 2 receiver's.
//!
//! **Its pitch, pressure and third dimension are its two channels'** (M1-100 sections 2.2.6 to
//! 2.2.8 and Appendix C): the two bends add, the pressure is the larger, and the Manager Channel's
//! CC 74 is an offset from the centre. Neither M1-100 nor M2-120 takes a zone out of tuning, so the
//! bends are on top of the pitch any note of its key would have. After its Note Off a note keeps its
//! Member Channel's bend, pressure and CC 74, and goes on following the Manager Channel.
//! Any other controller of a Member Channel, routed or not, is the Channel's and goes on acting
//! on its released notes; M1-100 Appendix A.4 advises a sender to end a note's own control at
//! its Note Off.
//!
//! **In Mono mode** (MPE's Mode 4, M1-100 section 2.2.4.2) a new note stops the older ones of its
//! Member Channel. The mode under it stays Poly, so no other rule of Mono applies.
//!
//! # The Manager Channel
//!
//! Its messages are common to the zone (M1-100 sections 2.1 and 2.3, M2-120 section 4.1), so they
//! are read on every channel of the zone. These are the pedals (CC 64 to 67 and 69), Reset All
//! Controllers, All Notes Off, every other Control Change, the Registered and Assignable
//! Controllers (Channel Tuning and tuning selections among them) and Program Change.
//!
//! The exceptions are:
//!
//! - what both kinds of channel have (M1-100 section 2.3.2): Pitch Bend, Channel Pressure and CC
//!   74, combined for each note, RPN 0 and the MPE Configuration Message;
//! - Portamento Control (CC 84), which names the source of one channel's next note;
//! - the Legato Footswitch (CC 68), which would make the channels Mono apart from MPE's Mode 4.
//!
//! A Manager Channel's Control Change or Program Change read on a Member Channel replaces what that
//! channel had. A later one of the Member Channel replaces it there. MPE says these are the zone's
//! (section 2.3) and gives no rule for the two together.
//!
//! Zones refuse on a Member Channel what M1-100 section 2.3.1 has a receiver ignore there. A Member
//! Channel's Reset All Controllers resets that channel and leaves the pedals, which are the
//! Manager's. A Mode message acts as All Notes Off on the channels the zone reads it for.
//!
//! Per-note messages (Poly Pressure and the MIDI 2.0 per-note controllers, bend and management) do
//! not reach a zone's notes. The exception is the Poly Pressure that MPE allows on a Manager
//! Channel: MPE's expression is by channel.
//!
//! # Controller Destination Setting
//!
//! Neither M1-100 nor M2-120 speaks of it, and it names a channel. One that names a Manager Channel
//! is read on every channel of the zone, and one that names a Member Channel on that channel alone.
//!
//! **A routed Control Change does only what its message says** (General MIDI 2 section 4.6.2). In a
//! zone too, a routed controller of the Manager Channel does its own job on no channel.
//!
//! **A routed CC 74 is not the third dimension.** Each note's stays where it was. M1-100 section
//! 2.2.8 has a receiver respond to CC 74 and combine both channels' values for each note, but
//! leaves what it controls to the maker. So the two still combine, and stop at the Note Off, as
//! [`note_routed_timbre`](tutti_midi_receiver::Receiver::note_routed_timbre).
//!
//! **Pitch Control is by note** where Channel Pressure or CC 74 is its source: each note's own
//! combined value times the range. A routed Channel Pressure stays the note's pressure, as outside
//! a zone (section 3.7 has it add to the sound's own response).
//!
//! # General MIDI inside a zone
//!
//! A zone is one instrument, with the Manager Channel's program (M1-100 section 2.3.3). Its keys
//! are pitches, so every channel of a zone plays melody, Channel 10 too: a Bank Select for drums
//! changes nothing there. Neither M1-100 nor M2-120 speaks of General MIDI, and General MIDI 2 not
//! of MPE.
//!
//! **A GM System message** resets notes, controllers and tuning as always, but leaves the zones
//! and their Pitch Bend Sensitivities, which are MPE's own settings. A channel of a zone is a
//! melody channel again after it, Channel 10 too, which the message alone would make a drum
//! channel. What [`chase`](Receiver::chase) writes leads to the same: the zones first, then
//! General MIDI 2's messages, its System On among them, which the zones stand through.
//!
//! # Changing zones
//!
//! An MPE Configuration Message, or [`set_layout`](Receiver::set_layout), stops every note of each
//! channel that enters or leaves MPE control, or moves to another zone. It returns the channel to
//! what the device's status gives it (M1-100 section 2.2.3, M2-120 section 3.3), and
//! [`Changes::reset`] names it.
//!
//! A Member Channel that enters a zone later, as it grows or takes channels from the other, is
//! first cleared as above. Then it gets what the Manager Channel has been told (M1-100 sections
//! 1.5.1, 2.1 and 2.3.1): pedals, controllers, numbered settings, program, routings, tuning
//! program, bank and equal temperament.
//!
//! Its own Pitch Bend, Channel Pressure and CC 74 start anew, and the Pitch Bend Sensitivities are
//! what the MPE Configuration Message sets (section 2.2.5), or what the zones keep. A Manager
//! Channel that enters MPE control itself has nothing to give, so it is cleared too. M1-100 has no
//! clause on a channel that joins a zone.
//!
//! # Capacity
//!
//! [`Receiver::new`] reserves all the memory from the [`Config`], and no message read after that
//! allocates. [`Receiver::chase`] does. No call reports more than [`Receiver::max_events`].

mod routing;

use alloc::vec::Vec;

use tutti_midi_receiver::{ChannelItem, ChannelValue, DataController, Event, NoteData};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice as midi1_voice;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{DataEntry, PitchBendSensitivity, Rpn};
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_mpe::{Layout, Zones, mcm};
use tutti_ump::midi2::{Bank, BendValue, ChannelVoice, ControlValue};
use tutti_ump::{Address, Group, Message, Ump, sysex7};
use tutti_units::{Losses, RoundFrom};
use tutti_universal_sysex::controller_destination_setting::{self, ControlSource, Ranges};
use tutti_universal_sysex::tuning::{KeyTable, Name, NoSuchTuning};
use tutti_universal_sysex::{Addressed, Recipient, Universal, universal};

use crate::channel::{PERCUSSION_BANK, Role};
use crate::receiver::{self as general_midi, Config};

/// What changed, taken by [`Receiver::take_changes`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Changes {
    /// What the General MIDI 2 receiver changed.
    pub general_midi: general_midi::Changes,
    /// The zones were set, or a Pitch Bend Sensitivity of a zone was:
    /// read [`Receiver::layout`] again.
    pub zones: bool,
    /// The channels that entered or left MPE control, or moved to another zone, and were cleared:
    /// read everything of them again.
    pub reset: Set<MidiChannel>,
}

/// The number of MIDI Channels.
const CHANNELS: usize = 16;

/// The most packets the zones' own messages take in a chase: the two configurations, and for
/// each channel its sensitivity, mode, Pitch Bend, Channel Pressure and CC 74, the CC 74 it
/// keeps while routed before them.
const ZONE_MESSAGES: usize = 2 + CHANNELS * 6;

/// A General MIDI 2 receiver with MPE zones.
///
/// `Id` is your own name for a note, and `L` holds the rules of the zones. See [the module
/// page](self), which has a complete example.
///
/// # Examples
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_general_midi::mpe::Receiver;
/// use tutti_general_midi::receiver::Config;
/// use tutti_ump::Group;
/// use tutti_units::Semitones;
/// use tutti_universal_sysex::tuning::Capacity;
///
/// let config = Config::new(
///     NonZeroUsize::new(64).unwrap(),
///     Semitones::new(48.0),
///     Capacity::DEFAULT,
/// );
/// let receiver = Receiver::<u32>::new(Group::MIN, config);
/// assert!(receiver.layout().is_none());
/// ```
#[derive(Debug)]
pub struct Receiver<Id, L = Zones> {
    group: Group,
    general_midi: general_midi::Receiver<Id>,
    /// The zones in use. Their Pitch Bend Sensitivities are those of the channels below, which
    /// [`layout`](Self::layout) fills in.
    zones: Option<L>,
    /// The zones the instrument configured, which [`reset`](Self::reset) returns to.
    initialized_layout: Option<L>,
    /// Whether each Manager Channel's zone plays one note on each Member Channel.
    monophonic: [bool; CHANNELS],
    /// The events of the last call, and how many have been taken.
    out: Vec<Event<Id>>,
    given: usize,
    zones_changed: bool,
    reset_channels: Set<MidiChannel>,
    refused: Losses,
}

/// The pedals of a whole zone, each on from 64 (M1-100 section 2.3.1).
const PEDALS: [ControllerNumber; 5] = [
    ControllerNumber::DAMPER_PEDAL,
    ControllerNumber::SOSTENUTO,
    ControllerNumber::SOFT_PEDAL,
    ControllerNumber::LEGATO_FOOTSWITCH,
    ControllerNumber::HOLD_2,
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

/// Whether `voice` is a message of a zone that is read on its own Channel alone, or is the
/// zone's: what both its Manager and its Member Channels have (M1-100 section 2.3.2), its
/// configuration, what is by note, and the Legato Footswitch.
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

/// `voice`, which the zone gives more than the Channel it arrived on, as the General MIDI 2
/// receiver reads it there, or `None` when it does not.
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

impl<Id: Copy + Eq, L: Layout> Receiver<Id, L> {
    /// Returns the most packets [`chase`](Self::chase) writes for a receiver built with
    /// `config`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::Receiver;
    /// use tutti_general_midi::receiver::Config;
    /// use tutti_units::Semitones;
    /// use tutti_universal_sysex::tuning::Capacity;
    /// # use core::num::NonZeroUsize;
    ///
    /// let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// assert!(Receiver::<u32>::chase_messages(&config) > 0);
    /// ```
    #[must_use]
    pub const fn chase_messages(config: &Config) -> usize {
        2 * config.chase_messages() + ZONE_MESSAGES + routing::MESSAGES
    }

    /// Returns the most events that one call of a receiver built with `config` can report.
    ///
    /// It is the General MIDI 2 receiver's figure ([`Config::max_events`]), plus what a Manager
    /// Channel's message adds by being read on each channel of its zone. Size a buffer with it if
    /// you copy events out.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::mpe::Receiver;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// assert!(Receiver::<u32>::max_events(&config) > config.max_events());
    /// ```
    #[must_use]
    pub const fn max_events(config: &Config) -> usize {
        config.max_events() + 4 * CHANNELS + 8 * config.kept_notes().get() + 16
    }

    /// Creates a receiver of `group`'s channels, with no zone.
    ///
    /// Its General MIDI 2 receiver is built with `config`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::mpe::Receiver;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// assert!(receiver.layout().is_none());
    /// ```
    #[must_use]
    pub fn new(group: Group, config: Config) -> Self {
        Self {
            group,
            out: Vec::with_capacity(Self::max_events(&config)),
            general_midi: general_midi::Receiver::new(group, config),
            zones: None,
            initialized_layout: None,
            monophonic: [false; CHANNELS],
            given: 0,
            zones_changed: false,
            reset_channels: Set::EMPTY,
            refused: Losses::ZERO,
        }
    }

    /// Returns this receiver with `layout` as the zones that your instrument sets up, or `None`.
    ///
    /// They apply from now on, and [`reset`](Self::reset) returns to them, as GM System Off
    /// (section 4.9.3) returns to the [`InitializedMode`](crate::receiver::InitializedMode). A
    /// device may be in MPE mode when it starts (M1-100 section 2.2.2). An MPE Configuration
    /// Message and [`set_layout`](Self::set_layout) change the zones in use, not these. Call it
    /// before the receiver reads anything: notes of a channel that changes zone are stopped with no
    /// event.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::mpe::Receiver;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let lower = Configuration::new(Kind::Lower, MemberCount::new(15).unwrap());
    /// let receiver = Receiver::<u32>::new(Group::MIN, config)
    ///     .with_initialized_layout(Some(Zones::from_zone(lower.into())));
    /// ```
    #[must_use]
    pub fn with_initialized_layout(mut self, layout: Option<L>) -> Self {
        self.initialized_layout = layout;
        self.set_layout(layout);
        self.begin();
        self.zones_changed = false;
        self.reset_channels = Set::EMPTY;
        let _ = self.general_midi.take_changes();
        self
    }

    /// Returns the zones in use, with the Pitch Bend Sensitivities their channels have now, or
    /// `None` for no zone.
    #[must_use]
    pub fn layout(&self) -> Option<L> {
        let mut layout = self.zones?;
        let state = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        for channel in MidiChannel::all() {
            if layout.manager_of(channel).is_some() {
                let range = state.channel(channel).pitch_bend_sensitivity();
                let sensitivity = PitchBendSensitivity::nearest(range);
                layout.set_pitch_bend_sensitivity(channel, sensitivity);
            }
        }
        Some(layout)
    }

    /// Returns the next event of the last call, or `None` when all have been taken.
    ///
    /// The events are the General MIDI 2 receiver's ([`Event`]), in the order to carry them out.
    /// The next call drops what you have not taken.
    pub fn next_event(&mut self) -> Option<Event<Id>> {
        let event = self.out.get(self.given).copied()?;
        self.given += 1;
        Some(event)
    }

    /// Returns what has changed since this was last taken.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::mpe::Receiver;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// let changes = receiver.take_changes();
    /// assert!(changes.zones);
    /// assert_eq!(changes.reset.len(), 8);
    /// ```
    pub fn take_changes(&mut self) -> Changes {
        Changes {
            general_midi: self.general_midi.take_changes(),
            zones: core::mem::take(&mut self.zones_changed),
            reset: core::mem::replace(&mut self.reset_channels, Set::EMPTY),
        }
    }

    /// Takes `layout` as the zones: what an MPE Profile enabled, what your application set, or
    /// `None` for no zone.
    ///
    /// The new zones keep of the old what [`Layout::take_over`] says.
    ///
    /// # Examples
    ///
    /// A zone that goes away stops its notes:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::mpe::Receiver;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// receiver.set_layout(Some(Zones::from_zone(lower.into())));
    /// # let key = NoteNumber::new(60).unwrap();
    /// # let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive(MidiChannel::new(1).unwrap(), on, 1, |_| None);
    /// receiver.set_layout(None);
    /// assert!(receiver.next_event().is_some());
    /// ```
    pub fn set_layout(&mut self, layout: Option<L>) {
        self.begin();
        let mut layout = layout;
        if let Some(new) = &mut layout {
            new.take_over(self.layout().as_ref());
        }
        self.apply(layout);
    }

    /// Turns a MIDI 1.0 message of `channel` into MIDI 2.0, ready for [`receive`](Self::receive).
    ///
    /// See [`general_midi::Receiver::translate`](crate::receiver::Receiver::translate). A Bank
    /// Select that the zones have a receiver ignore is not taken up: no later Program Change
    /// has it.
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        if let midi1_voice::Message::ControlChange { controller, value } = message
            && [
                ControllerNumber::BANK_SELECT,
                ControllerNumber::BANK_SELECT_LSB,
            ]
            .contains(&controller)
            && let Some(zones) = self.zones
            && let Some(manager) = zones.manager_of(channel)
        {
            let voice = ChannelVoice::control_change(controller, value.into());
            let monophonic = self.monophonic[manager.index()];
            zones.filter_received(channel, monophonic, voice)?;
        }
        self.general_midi.translate(channel, message)
    }

    /// Reads one channel message, and returns the note that a Note On started or a Note Off
    /// ended, or `None` if it was about no note.
    ///
    /// A Note On starts the note `id`. `choose` is as in
    /// [`general_midi::Receiver::receive`](crate::receiver::Receiver::receive). The
    /// [module page](self) says what a channel of a zone does. A message that the zones have a
    /// receiver ignore changes nothing.
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        self.begin();
        if let ChannelVoice::RegisteredController { controller, value } = message
            && let Ok(configuration) =
                mcm::Message::try_from((channel, controller, DataEntry::from(value)))
            && let Some(layout) = L::apply_configuration(self.layout(), configuration)
        {
            self.apply(layout);
            return None;
        }
        let Some((layout, manager)) = self
            .zones
            .and_then(|layout| Some((layout, layout.manager_of(channel)?)))
        else {
            return self.read(channel, message, id, choose);
        };
        let monophonic = self.monophonic[manager.index()];
        let voice = layout.filter_received(channel, monophonic, message)?;
        let member = channel != manager;
        match voice {
            ChannelVoice::NoteOn { .. } => {
                if monophonic && member {
                    self.stop_notes_of(channel);
                }
                self.read(channel, voice, id, choose)
            }
            ChannelVoice::NoteOff { .. }
            | ChannelVoice::PolyPressure { .. }
            | ChannelVoice::PitchBend(_)
            | ChannelVoice::ChannelPressure(_) => self.read(channel, voice, id, choose),
            ChannelVoice::ControlChange { controller, .. }
                if controller == ControllerNumber::SOUND_CONTROLLER_5 =>
            {
                self.read(channel, voice, id, choose)
            }
            ChannelVoice::RegisteredController { controller, .. }
            | ChannelVoice::RelativeRegisteredController { controller, .. }
                if controller == Rpn::PITCH_BEND_SENSITIVITY =>
            {
                // Read where it arrived, which works out a step from that Channel's value;
                // the zones' rules then say which other Channels it is for.
                let mut zones = self.layout()?;
                self.read(channel, voice, id, |_| None);
                let state = self
                    .general_midi
                    .universal_receiver()
                    .channel_voice_receiver();
                let range = state.channel(channel).pitch_bend_sensitivity();
                let sensitivity = PitchBendSensitivity::nearest(range);
                zones.set_pitch_bend_sensitivity(channel, sensitivity);
                self.set_sensitivities(&zones);
                self.zones_changed = true;
                None
            }
            _ => {
                if let ChannelVoice::ControlChange { controller, .. } = voice
                    && let Some(monophonic) = layout.mode_switch(channel, controller)
                {
                    self.monophonic[manager.index()] = monophonic;
                }
                self.fan_out(manager, channel, voice, id);
                None
            }
        }
    }

    /// Reads one system message for this device, as
    /// [`general_midi::Receiver::receive_universal`](crate::receiver::Receiver::receive_universal)
    /// does, and returns the message to send back, if one is asked for.
    ///
    /// A tuning message moves the notes of a zone as any others.
    ///
    /// # Examples
    ///
    /// See the example on
    /// [`general_midi::Receiver::receive_universal`](crate::receiver::Receiver::receive_universal).
    pub fn receive_universal(&mut self, heard: Addressed) -> Option<Addressed> {
        self.begin();
        if let Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message)) =
            heard.message
            && let Some(manager) = self.manager_of(message.channel)
        {
            let whole_zone = message.channel == manager;
            for each in MidiChannel::all() {
                let named = if whole_zone {
                    self.manager_of(each) == Some(manager)
                } else {
                    each == message.channel
                };
                if named {
                    let mut message = message;
                    message.channel = each;
                    let message = universal::RealTime::ControllerDestinationSetting(message);
                    self.general_midi.receive_universal(Addressed {
                        device_id: heard.device_id,
                        message: Universal::RealTime(message),
                    });
                    self.drain();
                }
            }
            return None;
        }
        let zones = self.layout();
        let (reply, reset) = self.general_midi.receive_universal_and_reset(heard);
        self.drain();
        if reset && let Some(zones) = zones {
            for channel in MidiChannel::all() {
                if let Some(manager) = zones.manager_of(channel) {
                    self.monophonic[manager.index()] = zones.is_monophonic(manager);
                    self.make_zone_channel(channel);
                }
            }
            self.set_sensitivities(&zones);
        }
        reply
    }

    /// Returns the General MIDI 2 receiver: the notes, pedals, controllers, tuning and Master
    /// settings.
    #[must_use]
    pub fn general_midi(&self) -> &general_midi::Receiver<Id> {
        &self.general_midi
    }

    /// Releases note `id` by a rule of your own.
    ///
    /// In a zone it keeps its Member Channel's values from here. See
    /// [`general_midi::Receiver::release`](crate::receiver::Receiver::release).
    ///
    /// # Examples
    ///
    /// See the example on [`general_midi::Receiver::end`](crate::receiver::Receiver::end).
    pub fn release(&mut self, id: Id) {
        self.general_midi.release(id);
    }

    /// Ends the sound of note `id` at once by a rule of your own.
    ///
    /// See [`general_midi::Receiver::stop`](crate::receiver::Receiver::stop).
    pub fn stop(&mut self, id: Id) {
        self.general_midi.stop(id);
    }

    /// Says that note `id` is fading out by a rule of your own.
    ///
    /// See [`general_midi::Receiver::stop_fading`](crate::receiver::Receiver::stop_fading).
    ///
    /// # Examples
    ///
    /// See the example on [`general_midi::Receiver::end`](crate::receiver::Receiver::end).
    pub fn stop_fading(&mut self, id: Id) {
        self.general_midi.stop_fading(id);
    }

    /// Says that note `id` has gone silent.
    ///
    /// See [`general_midi::Receiver::end`](crate::receiver::Receiver::end).
    ///
    /// # Examples
    ///
    /// See the example on [`general_midi::Receiver::end`](crate::receiver::Receiver::end).
    pub fn end(&mut self, id: Id) {
        self.general_midi.end(id);
    }

    /// Turns off every voice of every channel, as for an input that went quiet (General MIDI 2
    /// section 5.1).
    ///
    /// See [`general_midi::Receiver::turn_voices_off`](crate::receiver::Receiver::turn_voices_off)
    /// and [`active_sensing::Monitor`](tutti_midi1::active_sensing::Monitor).
    pub fn turn_voices_off(&mut self) {
        self.begin();
        self.general_midi.turn_voices_off();
        self.drain();
    }

    /// Forgets every note, key and pedal position, and keeps everything else.
    pub fn forget_notes(&mut self) {
        self.general_midi.forget_notes();
    }

    /// Returns to the power-up state, as the MIDI 1.0 System Reset message (`FF`) asks.
    ///
    /// [`receive`](Self::receive) reads channel messages only, so call this when your input sees a
    /// System Reset of this receiver's Group.
    ///
    /// A device may be in MPE mode at power-up (M1-100 section 2.2.2). So the zones return to those
    /// of [`with_initialized_layout`](Self::with_initialized_layout), at their default Pitch Bend
    /// Sensitivities, or to none. An instrument that starts in MPE mode gives there the Lower Zone
    /// of Member Channels 2 to 16 that the section recommends. General MIDI 2 says nothing about
    /// System Reset, so the rest is as [`new`](Self::new) made it, keeping what
    /// [`general_midi::Receiver::reset`](crate::receiver::Receiver::reset) keeps.
    ///
    /// The events are a Stop for every sounding note and a SoundOff for each channel, then what
    /// the returned zones do to their channels.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::system_message::Status;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::mpe::Receiver;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// receiver.set_layout(Some(Zones::from_zone(lower.into())));
    ///
    /// receiver.system_reset();
    /// assert!(receiver.layout().is_none());
    /// assert_eq!(receiver.general_midi().status(), Status::Initialized);
    /// ```
    pub fn system_reset(&mut self) {
        self.begin();
        // Off and on again, so that nothing of the zones in force is taken over.
        self.apply(None);
        for channel in MidiChannel::all() {
            self.general_midi.clear_channel(channel);
            self.drain();
        }
        // The reset below reports the end of every Channel's sounds.
        self.out
            .retain(|event| matches!(event, Event::Note(midi1::Event::Stop(_))));
        self.general_midi.reset();
        self.drain();
        self.monophonic = [false; CHANNELS];
        self.apply(self.initialized_layout);
    }

    /// Does [`system_reset`](Self::system_reset) and drops the events, for when you start your own
    /// sound anew.
    ///
    /// A GM System message leaves the zones; this returns them to the initial ones.
    pub fn reset(&mut self) {
        self.system_reset();
        self.begin();
    }

    /// Stores `table` as tuning program `program` of `bank`.
    ///
    /// See [`general_midi::Receiver::set_table`](crate::receiver::Receiver::set_table).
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
        self.begin();
        let stored = self.general_midi.set_table(bank, program, table);
        self.drain();
        stored
    }

    /// Clears the stored tunings, and reports what that moves.
    ///
    /// See [`general_midi::Receiver::clear_tunings`](crate::receiver::Receiver::clear_tunings).
    pub fn clear_tunings(&mut self) {
        self.begin();
        self.general_midi.clear_tunings();
        self.drain();
    }

    /// Names tuning program `program` of `bank`.
    ///
    /// See [`general_midi::Receiver::set_name`](crate::receiver::Receiver::set_name).
    ///
    /// # Errors
    ///
    /// [`NoSuchTuning`] if there is no room for that bank or program.
    ///
    /// # Examples
    ///
    /// See the example on
    /// [`general_midi::Receiver::set_name`](crate::receiver::Receiver::set_name).
    pub fn set_name(&mut self, bank: U7, program: U7, name: Name) -> Result<(), NoSuchTuning> {
        self.general_midi.set_name(bank, program, name)
    }

    /// What it could not keep, cumulative: the receiver's below, and the events that found no
    /// room.
    #[must_use]
    pub fn losses(&self) -> Losses {
        let mut losses = self.general_midi.losses();
        losses += self.refused;
        losses
    }

    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel> {
        self.zones?.manager_of(channel)
    }

    /// Starts a new list of events.
    fn begin(&mut self) {
        self.out.clear();
        self.given = 0;
    }

    /// Adds what the last call of the General MIDI 2 receiver reported.
    fn drain(&mut self) {
        while let Some(event) = self.general_midi.next_event() {
            self.push(event);
        }
    }

    fn push(&mut self, event: Event<Id>) {
        if self.out.len() < self.out.capacity() {
            self.out.push(event);
        } else {
            self.refused += Losses::refused(1);
        }
    }

    /// Gives the General MIDI 2 receiver `message` on `channel` and reports what it says.
    fn read(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Option<Id> {
        let note = self.general_midi.receive(channel, message, id, choose);
        self.drain();
        note
    }

    /// Stops every note `channel` sounds, released ones too.
    fn stop_notes_of(&mut self, channel: MidiChannel) {
        loop {
            let state = self
                .general_midi
                .universal_receiver()
                .channel_voice_receiver();
            let mut sounding = state.channel_notes().sounding_notes();
            let Some((id, ..)) = sounding.find(|&(_, on, _)| on == channel) else {
                return;
            };
            drop(sounding);
            self.general_midi.stop(id);
            self.push(Event::Note(midi1::Event::Stop(id)));
        }
    }

    /// Reads a message of a zone of `manager` on the Channels of the General MIDI 2 receiver it
    /// is for, having arrived on `channel`.
    fn fan_out(
        &mut self,
        manager: MidiChannel,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Id,
    ) {
        let Some(voice) = general_midi_voice_under_zone(message) else {
            return;
        };
        let controller = match voice {
            ChannelVoice::ControlChange { controller, .. } => Some(controller),
            _ => None,
        };
        // Portamento Control names the source of one Channel's next note.
        if channel == manager && controller != Some(ControllerNumber::PORTAMENTO_CONTROL) {
            for each in MidiChannel::all() {
                if self.manager_of(each) == Some(manager) {
                    self.read(each, voice, id, |_| None);
                }
            }
        } else if controller == Some(ControllerNumber::RESET_ALL_CONTROLLERS) {
            // The pedals of a Member Channel are its Manager's.
            self.general_midi.reset_controllers(channel);
            self.drain();
        } else {
            self.read(channel, voice, id, |_| None);
        }
    }

    /// Takes `layout` as the zones, clearing each channel whose Manager Channel it changes
    /// (M1-100 section 2.2.3).
    fn apply(&mut self, layout: Option<L>) {
        let old = self.zones;
        self.zones = layout;
        self.zones_changed = true;
        let manager_in =
            |zones: Option<L>, channel| zones.and_then(|zones| zones.manager_of(channel));
        let moved = |channel| manager_in(old, channel) != manager_in(layout, channel);
        for channel in MidiChannel::all().filter(|&channel| moved(channel)) {
            self.general_midi.set_manager(channel, None);
            self.drain();
            self.general_midi.clear_channel(channel);
            self.drain();
            self.reset_channels.insert(channel);
        }
        for channel in MidiChannel::all() {
            if let Some(manager) = manager_in(layout, channel) {
                self.general_midi.set_manager(channel, Some(manager));
                self.drain();
            }
            // A zone's mode is its configuration's until a mode message switches it.
            if manager_in(layout, channel) == Some(channel) {
                let configured = layout.is_some_and(|zones| zones.is_monophonic(channel));
                let was = old.is_some_and(|zones| zones.is_monophonic(channel));
                if moved(channel) || configured != was {
                    self.monophonic[channel.index()] = configured;
                }
            }
        }
        let Some(zones) = layout else {
            return;
        };
        for channel in MidiChannel::all().filter(|&channel| moved(channel)) {
            if zones.manager_of(channel).is_some() {
                self.make_zone_channel(channel);
            }
        }
        // Once every Channel is cleared: a Manager Channel may follow its Members above.
        for channel in MidiChannel::all().filter(|&channel| moved(channel)) {
            if let Some(manager) = zones.manager_of(channel)
                && manager != channel
            {
                self.follow_manager(manager, channel);
            }
        }
        self.set_sensitivities(&zones);
    }

    /// Gives a Member Channel that entered the zone of `manager` what that Channel has been told
    /// for the whole zone. Its Pitch Bend, Channel Pressure and CC 74 are its own, and start
    /// anew.
    fn follow_manager(&mut self, manager: MidiChannel, channel: MidiChannel) {
        self.general_midi.copy_channel(manager, channel);
        self.drain();
        let timbre = DataController::new(ControllerNumber::SOUND_CONTROLLER_5);
        let own = [
            Some(ChannelItem::Value(ChannelValue::PitchBend)),
            Some(ChannelItem::Value(ChannelValue::Pressure)),
            timbre.map(ChannelItem::Controller),
        ];
        for item in own.into_iter().flatten() {
            self.general_midi.return_item(channel, item);
            self.drain();
        }
    }

    /// Gives each channel of `zones` the Pitch Bend Sensitivity they say.
    fn set_sensitivities(&mut self, zones: &L) {
        for channel in MidiChannel::all() {
            let Some(sensitivity) = zones.pitch_bend_sensitivity(channel) else {
                continue;
            };
            let state = self
                .general_midi
                .universal_receiver()
                .channel_voice_receiver();
            let range = state.channel(channel).pitch_bend_sensitivity();
            if PitchBendSensitivity::nearest(range) != sensitivity {
                self.general_midi
                    .set_pitch_bend_sensitivity(channel, sensitivity);
                self.drain();
            }
        }
    }

    /// A Channel of a zone is a Melody Channel, polyphonic under the zone's own mode.
    fn make_zone_channel(&mut self, channel: MidiChannel) {
        self.general_midi.set_role(channel, Role::Melody);
        self.drain();
        self.general_midi.set_mono(channel, false);
        self.drain();
    }

    /// Writes the CC 74 that each routed channel of a zone keeps for its third dimension.
    fn chase_kept_timbre(&self, mut emit: impl FnMut(Ump)) {
        let state = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let initial = self.general_midi.initial_values();
        let controller = ControllerNumber::SOUND_CONTROLLER_5;
        for channel in MidiChannel::all() {
            let kept = state.channel(channel).controller(controller);
            if self.manager_of(channel).is_some()
                && state.routed_timbre(channel).is_some()
                && kept != initial.controller(controller)
            {
                emit(self.packet(channel, ChannelVoice::control_change(controller, kept)));
            }
        }
    }

    /// Writes the MPE Configuration Messages of the zones in use.
    fn chase_configuration(&self, mut emit: impl FnMut(Ump)) {
        let configuration = self
            .zones
            .map_or([None, None], |zones| zones.configuration_messages());
        for message in configuration.into_iter().flatten() {
            let (channel, voice) = message.to_channel_voice();
            emit(self.packet(channel, voice));
        }
    }

    /// Writes what each channel of a zone has of what is its own: its sensitivity, its mode,
    /// its Pitch Bend, Channel Pressure and CC 74.
    fn chase_controls(&self, mut emit: impl FnMut(Ump)) {
        let Some(zones) = self.layout() else {
            return;
        };
        let state = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let initial = self.general_midi.initial_values();
        let controller = ControllerNumber::SOUND_CONTROLLER_5;
        for channel in MidiChannel::all() {
            let Some(manager) = zones.manager_of(channel) else {
                continue;
            };
            let mut send = |voice: ChannelVoice| emit(self.packet(channel, voice));
            let lowest = MidiChannel::all()
                .find(|&each| each != manager && zones.manager_of(each) == Some(manager));
            if (channel == manager || lowest == Some(channel))
                && let Some(sensitivity) = zones.pitch_bend_sensitivity(channel)
            {
                send(ChannelVoice::RegisteredController {
                    controller: Rpn::PITCH_BEND_SENSITIVITY,
                    value: ControlValue::from(sensitivity.to_data_entry()),
                });
            }
            let monophonic = self.monophonic[manager.index()];
            if lowest == Some(channel) && monophonic != zones.is_monophonic(manager) {
                let (mode, count) = if monophonic {
                    (
                        ControllerNumber::MONO_MODE_ON,
                        const { U7::new(1).unwrap() },
                    )
                } else {
                    (ControllerNumber::POLY_MODE_ON, U7::MIN)
                };
                send(ChannelVoice::control_change(mode, count.into()));
            }
            let settings = state.channel(channel);
            let bend = BendValue::round_from(settings.pitch_bend());
            if bend != BendValue::CENTER {
                send(ChannelVoice::PitchBend(bend));
            }
            let pressure = ControlValue::round_from(settings.pressure());
            if pressure != ControlValue::MIN {
                send(ChannelVoice::ChannelPressure(pressure));
            }
            let start = initial.controller(controller);
            let (position, carried) = match state.routed_timbre(channel) {
                Some(routed) => (routed.position, settings.controller(controller)),
                None => (settings.controller(controller), start),
            };
            if position != carried {
                send(ChannelVoice::control_change(controller, position));
            }
        }
    }

    /// Writes the messages that bring a fresh receiver with the same configuration to this one's
    /// zones and channels.
    ///
    /// It writes at most [`chase_messages`](Self::chase_messages) packets. Feed the new receiver
    /// every one in order, as [`general_midi::Receiver::chase`](crate::receiver::Receiver::chase)
    /// says.
    ///
    /// The zones come first, since entering one resets a channel. There is an MPE Configuration
    /// Message for each, and before them one that turns off each
    /// [initialized](Self::with_initialized_layout) zone this receiver no longer has. Zones that no
    /// such message configures (the MPE Profile's) you give to the new receiver with
    /// [`set_layout`](Self::set_layout) before the first packet.
    ///
    /// Then comes the General MIDI 2 receiver's chase, the Manager Channels and the channels in no
    /// zone before the Member Channels. Then what each Member Channel has apart from its Manager
    /// Channel. Then the CC 74 that keeps each routed channel's third dimension where it is, and
    /// the Controller Destination Settings with the pedals they shape, in an order where no later
    /// message disturbs a channel (General MIDI 2 section 4.6.2, M1-100 section 2.3.1). What the
    /// routings return to a default is written again. Last comes each zone channel's sensitivity,
    /// mode, Pitch Bend, Channel Pressure and CC 74.
    ///
    /// It copies the General MIDI 2 receiver to make its record, so it allocates: it is for the
    /// control side.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::mpe::Receiver;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_mpe::Zones;
    /// # use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// # let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// receiver.set_layout(Some(Zones::from_zone(lower.into())));
    ///
    /// let mut packets = 0;
    /// receiver.chase(|_| packets += 1);
    /// assert!(packets > 0 && packets <= Receiver::<u32>::chase_messages(&config));
    /// ```
    pub fn chase(&self, mut emit: impl FnMut(Ump)) {
        self.chase_deactivations(&mut emit);
        self.chase_configuration(&mut emit);
        if self.zones.is_none() {
            self.general_midi.chase(&mut emit);
            return;
        }
        for members in [false, true] {
            self.general_midi.chase_without_routes(|ump| {
                if self.is_chased(ump, members) {
                    emit(ump);
                }
            });
        }
        self.chase_members(&mut emit);
        // After the General MIDI 2 receiver's GM System message, which resets the zones'
        // Channels, and before the routings, which leave the third dimension where it is.
        self.chase_kept_timbre(&mut emit);
        self.chase_routes(&mut emit);
        self.chase_controls(&mut emit);
    }

    /// Pairs every Member Channel of a zone with the zone's Manager Channel.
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
                // The pedals are written with the routings, and what is a channel's own
                // with the zones'.
                if !is_for_zone_only(voice)
                    && !matches!(voice, ChannelVoice::ControlChange { controller, .. }
                        if is_pedal(controller))
                {
                    emit(self.packet(channel, voice));
                }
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
            let poly = !self.zones.is_some_and(|zones| zones.is_monophonic(manager));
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
        let routing = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel);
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
        reset.reset_controller(controller, &self.general_midi.initial_values());
        state.chase(&reset, |voice| {
            emit(self.packet(channel, voice));
        });
    }

    /// Whether `channel` was told `controller`, or has its value or position away from the
    /// start.
    fn moved_from_start(&self, channel: MidiChannel, controller: ControllerNumber) -> bool {
        let lower = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let state = lower.channel(channel);
        let initial = self.general_midi.initial_values();
        let routed = self.routed_position(channel);
        if routed.is_some_and(|(number, position)| {
            number == controller && position != initial.controller(number)
        }) {
            return true;
        }
        [Some(controller), controller.lsb()]
            .into_iter()
            .flatten()
            .any(|number| {
                state.last_told(number).is_some()
                    || state.controller(number) != initial.controller(number)
            })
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
                None => {
                    self.chase_pressure_routing(channel, false, emit);
                    self.chase_control_routing(channel, emit);
                    self.chase_position(channel, emit);
                }
                Some(manager) if manager == channel => self.chase_zone_routes(manager, emit),
                Some(_) => {}
            }
        }
    }

    /// Writes the routings of a zone with its pedals ([`routing`]), then every Channel's
    /// ranges and positions, and again what the routings on the way returned to a default.
    fn chase_zone_routes(&self, manager: MidiChannel, emit: &mut impl FnMut(Ump)) {
        let channels = || {
            let members = self.members().filter(move |&(_, of)| of == manager);
            [manager]
                .into_iter()
                .chain(members.map(|(channel, _)| channel))
        };
        for channel in channels() {
            let clear = self.clears_pressure(channel);
            self.chase_pressure_routing(channel, clear, emit);
        }
        let spare = self.chase_zone_controls(manager, emit);
        // The Manager Channel's ranges came with its routing: after it each would route
        // every Channel again.
        for channel in channels().skip(1) {
            self.chase_control_routing(channel, emit);
        }
        for channel in channels() {
            // What the Manager Channel's write of a number brought every Channel of the zone.
            if let Some((controller, value)) = self.routed_position(channel) {
                let state = self
                    .general_midi
                    .universal_receiver()
                    .channel_voice_receiver()
                    .channel(channel);
                let initial = self.general_midi.initial_values();
                let written = state.last_told(controller).is_some()
                    || value != initial.controller(controller)
                    || self.moved_from_start(manager, controller);
                // The pedals are where the walk left them. A lifted switch of the Manager
                // Channel has its value for its position, and written again would lift it on
                // every Channel.
                let voice = ChannelVoice::control_change(controller, value);
                if written
                    && !is_for_zone_only(voice)
                    && !is_pedal(controller)
                    && (channel != manager
                        || controller != ControllerNumber::PORTAMENTO_ON_OFF
                        || value.to_u7().is_on()
                        || state.controller(controller) != value)
                {
                    emit(self.packet(channel, voice));
                }
            }
        }
        let routed = self
            .routed_controller(manager)
            .filter(|&of| !is_pedal(of) && !routing::is_zone_only_controller(of));
        for controller in [Some(spare), routed].into_iter().flatten() {
            // The Manager Channel's write reaches every Channel, so it comes first.
            if routed != Some(controller) {
                self.chase_controller(manager, controller, emit);
            }
            for channel in channels().skip(1) {
                if self.routed_controller(channel) != Some(controller) {
                    self.tell(channel, controller, emit);
                }
            }
        }
    }

    /// Whether a Channel Pressure that `channel` routes nowhere has to be said so, for a
    /// successor that routed it by its Manager Channel's message.
    /// The routed controller of `channel` and where it is.
    fn routed_position(&self, channel: MidiChannel) -> Option<(ControllerNumber, ControlValue)> {
        let routing = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel);
        let routed = routing.control_change?;
        let number = ControllerNumber::new(routed.controller.get())?;
        Some((number, routed.position))
    }

    /// Where `controller` of `channel` is: its routed position, or its value.
    pub(super) fn position(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
    ) -> ControlValue {
        match self.routed_position(channel) {
            Some((routed, position)) if routed == controller => position,
            _ => self
                .general_midi
                .universal_receiver()
                .channel_voice_receiver()
                .channel(channel)
                .controller(controller),
        }
    }

    /// Writes a route of `controller` of `channel` with no destinations.
    pub(super) fn chase_routing_away(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
        emit: &mut impl FnMut(Ump),
    ) {
        let Some(number) = controller_destination_setting::ControllerNumber::new(controller.get())
        else {
            return;
        };
        let source = ControlSource::ControlChange(number);
        self.chase_destinations(channel, source, Ranges::default(), emit);
    }

    fn chase_position(&self, channel: MidiChannel, emit: &mut impl FnMut(Ump)) {
        let Some((controller, value)) = self.routed_position(channel) else {
            return;
        };
        let state = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver()
            .channel(channel);
        let initial = self.general_midi.initial_values();
        if state.last_told(controller).is_some() || value != initial.controller(controller) {
            emit(self.packet(channel, ChannelVoice::control_change(controller, value)));
        }
    }

    fn chase_pressure_routing(
        &self,
        channel: MidiChannel,
        clear: bool,
        emit: &mut impl FnMut(Ump),
    ) {
        let ranges = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel)
            .channel_pressure;
        if clear || ranges != Ranges::default() {
            self.chase_destinations(channel, ControlSource::ChannelPressure, ranges, emit);
        }
    }

    pub(super) fn chase_control_routing(&self, channel: MidiChannel, emit: &mut impl FnMut(Ump)) {
        let routing = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel);
        if let Some(routed) = routing.control_change {
            let source = ControlSource::ControlChange(routed.controller);
            self.chase_destinations(channel, source, routed.ranges, emit);
        }
    }

    fn chase_destinations(
        &self,
        channel: MidiChannel,
        source: ControlSource,
        ranges: Ranges,
        emit: &mut impl FnMut(Ump),
    ) {
        let empty = controller_destination_setting::Message::new(source, channel);
        let message = ranges.destinations().fold(empty, |message, destination| {
            message.with_destination(destination).unwrap_or(message)
        });
        let message = universal::RealTime::ControllerDestinationSetting(message);
        let addressed = Addressed {
            device_id: Recipient::AllCall,
            message: Universal::RealTime(message),
        };
        let payload = addressed.payload();
        let payload = sysex7::Payload::from(payload.as_slice());
        sysex7::Packets::from_payload(self.group, payload).for_each(emit);
    }

    fn clears_pressure(&self, channel: MidiChannel) -> bool {
        let none = |of| {
            self.general_midi
                .universal_receiver()
                .controller_destinations(of)
                .channel_pressure
                == Ranges::default()
        };
        self.manager_of(channel)
            .is_some_and(|manager| !none(manager) && none(channel))
    }

    /// Writes the MPE Configuration Message that turns off each zone a fresh receiver starts
    /// with and this one does not have.
    fn chase_deactivations(&self, emit: &mut impl FnMut(Ump)) {
        let kinds = |layout: Option<&L>| {
            layout
                .map_or([None, None], Layout::configuration_messages)
                .map(|message| message.map(mcm::Message::kind))
        };
        let now = kinds(self.zones.as_ref());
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

    /// Whether the pass of the Member Channels (`members`), or the one before it, writes `ump`
    /// of the General MIDI 2 receiver's chase.
    fn is_chased(&self, ump: Ump, members: bool) -> bool {
        let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() else {
            return !members;
        };
        let Some(manager) = self.manager_of(address.channel) else {
            return !members;
        };
        // A mode under a zone is the zone's, which its own chase writes, and the pedals are
        // written with the routings.
        let of_the_zone = is_for_zone_only(voice)
            || matches!(voice, ChannelVoice::ControlChange { controller, .. }
                if is_mode_message(controller) || is_pedal(controller));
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
}

impl<Id: Copy + Eq, L: Layout> Clone for Receiver<Id, L> {
    /// A copy with the original's room: a derived clone would shrink it, and a message would
    /// then allocate.
    fn clone(&self) -> Self {
        Self {
            group: self.group,
            general_midi: self.general_midi.clone(),
            zones: self.zones,
            initialized_layout: self.initialized_layout,
            monophonic: self.monophonic,
            out: Vec::with_capacity(self.out.capacity()),
            given: 0,
            zones_changed: self.zones_changed,
            reset_channels: self.reset_channels,
            refused: self.refused,
        }
    }
}
