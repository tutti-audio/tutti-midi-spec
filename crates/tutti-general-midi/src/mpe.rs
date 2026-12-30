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
//! other ([`Modes::Own`](crate::receiver::Modes::Own)), so it reads no GM System message and
//! takes no Controller Destination Setting:
//!
//! ```
//! # use core::num::NonZeroUsize;
//! # use tutti_general_midi::mpe::Receiver;
//! # use tutti_ump::Group;
//! # use tutti_units::Semitones;
//! # use tutti_universal_sysex::tuning::Capacity;
//! use tutti_general_midi::receiver::{Config, InitializedMode, Modes};
//! use tutti_midi1::receiver::PedalsAndModes;
//!
//! # let notes = NonZeroUsize::new(64).unwrap();
//! let config = Config::new(notes, Semitones::new(48.0), Capacity::DEFAULT)
//!     .with_modes(Modes::Own(InitializedMode::PLAIN, PedalsAndModes::Apply));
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
//! Channel: MPE's expression is by channel. M2-120 section 4.11 defines no response to a MIDI 2.0
//! Per-Note Controller, which this receiver ignores.
//!
//! # Controller Destination Setting
//!
//! A device without General MIDI ([`Modes::Own`](crate::receiver::Modes::Own)) ignores it, in a
//! zone and out of one, so what follows is a device that has General MIDI.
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

mod chase;
mod routing;
mod ump;
mod zoning;

use alloc::vec::Vec;
use tutti_midi_receiver::PutBack;

use tutti_midi_receiver::{ChannelItem, Event, LiftedPedals, NoteData, ParserState};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice as midi1_voice;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{PitchBendSensitivity, Rpn};
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_mpe::{Layout, Zones};
use tutti_ump::Group;
use tutti_ump::midi2::{Bank, ChannelVoice, ControlValue};
use tutti_units::Losses;
use tutti_universal_sysex::Addressed;
use tutti_universal_sysex::tuning::{KeyTable, Name, NoSuchTuning};

use crate::channel::{PERCUSSION_BANK, Role};
use crate::receiver::{self as general_midi, Config};
use zoning::{Device, Zoning};

pub use chase::{ChaseCursor, ChaseRecord, Checkpoint};
pub use ump::Taken;

/// What changed, taken by [`Receiver::take_changes`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Changes {
    /// What the General MIDI 2 receiver changed.
    pub general_midi: general_midi::Changes,
    /// The zones were set, or a Pitch Bend Sensitivity of a zone was:
    /// read [`Receiver::layout`] again.
    pub zones: bool,
    /// The channels that entered or left MPE control, or moved to another zone, and were cleared,
    /// and every channel after a [System Reset](Receiver::system_reset): read everything of them
    /// again.
    pub reset: Set<MidiChannel>,
}

/// The number of MIDI Channels.
const CHANNELS: usize = 16;

/// The most packets the zones' own messages take in a chase, past what the two walks and the
/// routings write: for each zone five Configuration Messages of four packets each (turned off,
/// set up at its widest and as it is where values were put back, and turned off and set up
/// again by the walk); for each channel a routing put away, its program, its
/// sensitivity and its third dimension; and for each zone its pedals and its mode twice.
const ZONE_MESSAGES: usize = 2 * 5 * 4 + CHANNELS * 5 + 2 * (PEDALS.len() + 2);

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
    /// The most Member Channels each zone had since the last System Reset.
    widest: [u8; 2],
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

/// The receiver's General MIDI 2 receiver, whose events go to its own.
struct Live<'a, Id> {
    general_midi: &'a mut general_midi::Receiver<Id>,
    out: &'a mut Vec<Event<Id>>,
    refused: &'a mut Losses,
    zones_changed: &'a mut bool,
    reset_channels: &'a mut Set<MidiChannel>,
}

impl<Id: Copy + Eq + core::hash::Hash> Live<'_, Id> {
    fn drain(&mut self) {
        while let Some(event) = self.general_midi.next_event() {
            self.push(event);
        }
    }

    fn push(&mut self, event: Event<Id>) {
        if self.out.len() < self.out.capacity() {
            self.out.push(event);
        } else {
            *self.refused += Losses::refused(1);
        }
    }
}

impl<Id: Copy + Eq + core::hash::Hash> Device for Live<'_, Id> {
    type Id = Id;

    fn report_zones(&mut self) {
        *self.zones_changed = true;
    }

    fn report_reset(&mut self, channel: MidiChannel) {
        self.reset_channels.insert(channel);
    }

    fn settings(&self) -> &tutti_midi_receiver::Receiver<Id> {
        self.general_midi
            .universal_receiver()
            .channel_voice_receiver()
    }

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

    fn read_universal(&mut self, heard: Addressed) -> (Option<Addressed>, bool) {
        let read = self.general_midi.receive_universal_and_reset(heard);
        self.drain();
        read
    }

    fn set_manager(&mut self, channel: MidiChannel, manager: Option<MidiChannel>) {
        self.general_midi.set_manager(channel, manager);
        self.drain();
    }

    fn clear_channel(&mut self, channel: MidiChannel) {
        self.general_midi.clear_channel(channel);
        self.drain();
    }

    fn copy_channel(&mut self, from: MidiChannel, to: MidiChannel) {
        self.general_midi.copy_channel(from, to);
        self.drain();
    }

    fn return_item(&mut self, channel: MidiChannel, item: ChannelItem) {
        self.general_midi.return_item(channel, item);
        self.drain();
    }

    fn set_pitch_bend_sensitivity(&mut self, channel: MidiChannel, range: PitchBendSensitivity) {
        self.general_midi.set_pitch_bend_sensitivity(channel, range);
        self.drain();
    }

    fn set_role(&mut self, channel: MidiChannel, role: Role) {
        self.general_midi.set_role(channel, role);
        self.drain();
    }

    fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        self.general_midi.set_mono(channel, mono);
        self.drain();
    }

    fn reset_controllers(&mut self, channel: MidiChannel) {
        self.general_midi.reset_controllers(channel);
        self.drain();
    }

    fn count_put_back(&mut self, kind: PutBack) {
        self.general_midi.count_put_back(kind);
    }

    fn stop_notes_of(&mut self, channel: MidiChannel) {
        loop {
            let mut sounding = self.settings().channel_notes().sounding_notes();
            let Some((id, ..)) = sounding.find(|&(_, on, _)| on == channel) else {
                return;
            };
            drop(sounding);
            self.general_midi.stop(id);
            self.push(Event::Note(midi1::Event::Stop(id)));
        }
    }
}

/// Whether `message` is a Bank Select that the zone of `channel` ignores.
fn ignores_bank_select<L: Layout>(
    zones: Option<&L>,
    monophonic: &[bool; CHANNELS],
    channel: MidiChannel,
    message: midi1_voice::Message,
) -> bool {
    let midi1_voice::Message::ControlChange { controller, value } = message else {
        return false;
    };
    let bank = [
        ControllerNumber::BANK_SELECT,
        ControllerNumber::BANK_SELECT_LSB,
    ];
    let Some((zones, manager)) = zones.and_then(|zones| Some((zones, zones.manager_of(channel)?)))
    else {
        return false;
    };
    let voice = ChannelVoice::control_change(controller, value.into());
    bank.contains(&controller)
        && zones
            .filter_received(channel, monophonic[manager.index()], voice)
            .is_none()
}

impl<Id: Copy + Eq + core::hash::Hash, L: Layout> Receiver<Id, L> {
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
        // Two walks of General MIDI 2's, the zones and their routings, all of it twice where a
        // return to the start goes before the walk.
        2 * (2 * config.walk_messages() + ZONE_MESSAGES + routing::MESSAGES)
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
            widest: [0; 2],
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
        let state = self.general_midi.universal_receiver();
        zoning::layout_of(self.zones, state.channel_voice_receiver())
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
        if ignores_bank_select(self.zones.as_ref(), &self.monophonic, channel, message) {
            return None;
        }
        // What a number was last sent, for whoever reads controllers by number, has the reach
        // of its message: sent to a Manager Channel, every Channel of the zone was sent it.
        if let midi1_voice::Message::ControlChange { controller, value } = message
            && self.manager_of(channel) == Some(channel)
        {
            for each in MidiChannel::all() {
                if each != channel && self.manager_of(each) == Some(channel) {
                    self.general_midi.set_last_received(each, controller, value);
                }
            }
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
        self.zoning().receive(channel, message, id, choose)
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
        self.zoning().receive_universal(heard)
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
    /// and [`active_sensing::Monitor`](tutti_midi1::active_sensing::Monitor). It returns the
    /// pedals that came up.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_general_midi::mpe::Receiver;
    /// use tutti_general_midi::receiver::Config;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::MidiChannel;
    /// use tutti_mpe::Zones;
    /// use tutti_ump::Group;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// use tutti_units::Semitones;
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// let notes = NonZeroUsize::new(16).unwrap();
    /// let config = Config::new(notes, Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, config);
    /// let down = ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// receiver.receive(MidiChannel::MIN, down, 1, |_| None);
    ///
    /// assert!(receiver.turn_voices_off().damper.contains(MidiChannel::MIN));
    /// assert!(receiver.turn_voices_off().damper.is_empty());
    /// ```
    pub fn turn_voices_off(&mut self) -> LiftedPedals {
        self.begin();
        let lifted = self.general_midi.turn_voices_off();
        self.drain();
        lifted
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
    /// the returned zones do to their channels. [`Changes::reset`] names every channel.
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
        // A System Reset is one more thing that put values back, after those before it: the
        // count of those stays, and the zones it returns to the initial ones are told as a
        // message would tell them.
        let had = *self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver()
            .put_backs();
        self.general_midi.reset();
        self.general_midi.set_put_backs(had);
        for kind in [PutBack::System, PutBack::LowerZone, PutBack::UpperZone] {
            self.general_midi.count_put_back(kind);
        }
        self.drain();
        self.monophonic = [false; CHANNELS];
        self.widest = [0; 2];
        self.apply(self.initialized_layout);
        self.reset_channels = MidiChannel::all().collect();
    }

    /// Does [`system_reset`](Self::system_reset) and drops the events, for when you start your own
    /// sound anew.
    ///
    /// A GM System message leaves the zones; this returns them to the initial ones.
    pub fn reset(&mut self) {
        self.system_reset();
        // No message asked for it, so nothing was said.
        self.general_midi.forget_said();
        self.begin();
    }

    /// Returns where the MIDI 1.0 input stands, for
    /// [`restore_parser_state`](Self::restore_parser_state): the selection, the Data Entry half
    /// and the Bank Select that a half sent sequence has left, which no chase carries. The zones
    /// keep nothing of the sort.
    #[must_use]
    pub fn parser_state(&self) -> ParserState {
        self.general_midi.parser_state()
    }

    /// Puts the MIDI 1.0 input where `state` was read, from this receiver or another
    /// ([`general_midi::Receiver::restore_parser_state`]).
    pub fn restore_parser_state(&mut self, state: &ParserState) {
        self.general_midi.restore_parser_state(state);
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
        self.zoning().device.drain();
    }

    /// Takes `layout` as the zones, clearing each channel whose Manager Channel it changes
    /// (M1-100 section 2.2.3).
    fn zoning(&mut self) -> Zoning<'_, Live<'_, Id>, L> {
        Zoning {
            device: Live {
                general_midi: &mut self.general_midi,
                out: &mut self.out,
                refused: &mut self.refused,
                zones_changed: &mut self.zones_changed,
                reset_channels: &mut self.reset_channels,
            },
            zones: &mut self.zones,
            monophonic: &mut self.monophonic,
            widest: &mut self.widest,
        }
    }

    fn apply(&mut self, layout: Option<L>) {
        self.zoning().apply(layout);
    }
}

impl<Id: Copy + Eq + core::hash::Hash, L: Layout> Clone for Receiver<Id, L> {
    /// A copy with the original's room: a derived clone would shrink it, and a message would
    /// then allocate.
    fn clone(&self) -> Self {
        Self {
            group: self.group,
            general_midi: self.general_midi.clone(),
            zones: self.zones,
            initialized_layout: self.initialized_layout,
            monophonic: self.monophonic,
            widest: self.widest,
            out: Vec::with_capacity(self.out.capacity()),
            given: 0,
            zones_changed: self.zones_changed,
            reset_channels: self.reset_channels,
            refused: self.refused,
        }
    }
}
