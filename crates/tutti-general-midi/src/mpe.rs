//! A General MIDI 2 device that also takes MPE: each note can bend and be pressed on its own.
//!
//! *MPE* (MIDI Polyphonic Expression) is a way for a controller to give each note its own channel,
//! so that one finger can bend one note of a chord. A group of channels used this way is a *zone*.
//! One channel of it, the *Manager Channel*, carries what is common to all notes. The others, the
//! *Member Channels*, carry one note each. The specification is M1-100, and the MPE Profile is
//! M2-120.
//!
//! [`Receiver`] joins [`crate::receiver::Receiver`], which keeps every note, with
//! [`tutti_mpe::receiver::Receiver`], which gives a zone's notes their pitch, pressure and third
//! dimension. A *third dimension* is one more knob for each note, such as how far up the key a
//! finger is.
//!
//! A zone's notes follow every rule that other notes follow. An instrument that is not General
//! MIDI turns its drum channels off in the [`InitializedMode`](crate::receiver::InitializedMode).
//!
//! # Examples
//!
//! Set up a zone of 7 Member Channels, then bend one note:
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
//!
//! # What to give it
//!
//! Give it what the General MIDI 2 receiver is given: [`receive`](Receiver::receive), with MIDI 1.0
//! messages through [`translate`](Receiver::translate), and
//! [`receive_universal`](Receiver::receive_universal). Also give it the zones that an MPE Profile
//! enabled, with [`set_layout`](Receiver::set_layout). An MPE Configuration Message sets them by
//! itself. A channel in no zone behaves as without this module.
//!
//! # A note of a zone
//!
//! **It starts, stays and stops like any note.** The damper, Sostenuto, re-damper, All Notes Off,
//! All Sound Off, drum groups and Active Sensing are the General MIDI 2 receiver's. Its
//! [`Event::GeneralMidi`] says start, release and stop.
//!
//! **Its pitch, pressure and third dimension are its zone's** (M1-100 sections 2.2.6 to 2.2.8 and
//! Appendix C). Each is an [`Event::Expression`] when it moves. The pitch is the Member Channel's
//! Pitch Bend plus the Manager Channel's, on top of the pitch any note of its key would have (its
//! tuning, Channel Tuning and Master Tuning, or its Attribute Pitch). Neither M1-100 nor M2-120
//! takes a zone out of tuning.
//!
//! A Member Channel's Pitch Bend, Channel Pressure and CC 74 are read nowhere else. A Manager
//! Channel's Pitch Bend and Channel Pressure reach released notes of its zone too. A Member
//! Channel's stop at the Note Off.
//!
//! **In Mono mode** (MPE's Mode 4, M1-100 section 2.2.4.2) a new note stops the older one of its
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
//! **A routed CC 74 is not the third dimension.** Each note's stays where it was, and no event
//! tells it. M1-100 section 2.2.8 has a receiver respond to CC 74 and combine both channels' values
//! for each note, but leaves what it controls to the maker. So the two still combine, and stop at
//! the Note Off, as the position of [`routed_control`](Receiver::routed_control).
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
//! of MPE. A GM System message resets notes, controllers and tuning as always, but leaves the zones
//! and their Pitch Bend Sensitivities, which are MPE's own settings.
//!
//! # Changing zones
//!
//! An MPE Configuration Message, or [`set_layout`](Receiver::set_layout), stops every note of each
//! channel that enters or leaves MPE control, or moves to another zone. It returns the channel to
//! what the device's status gives it (M1-100 section 2.2.3, M2-120 section 3.3).
//!
//! A Member Channel that enters a zone later, as it grows or takes channels from the other, is
//! first cleared as above. Then it gets what the Manager Channel has been told (M1-100 sections
//! 1.5.1, 2.1 and 2.3.1): pedals, controllers, numbered settings, program, routings, tuning
//! program, bank and equal temperament.
//!
//! Its Pitch Bend, Channel Pressure and CC 74 are combined with the new channel's own. The Pitch
//! Bend Sensitivities are what the MPE Configuration Message sets (section 2.2.5), or what the
//! zones keep. A Manager Channel that enters MPE control itself has nothing to give, so it is
//! cleared too. M1-100 has no clause on a channel that joins a zone.
//!
//! # Capacity
//!
//! [`Receiver::new`] reserves all the memory from the [`Config`], and no message read after that
//! allocates. [`Receiver::chase`] does. No call reports more than [`Receiver::max_events`].

mod routing;

use alloc::vec::Vec;

use tutti_midi_receiver::{ItemSet, NoteData};
use tutti_midi_receiver::{NoteControl, NoteEvent, NotePitch};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_mpe::receiver::{self as mpe, NoteExpression};
use tutti_mpe::{Layout, Zones, mcm};
use tutti_ump::midi2::{Bank, ChannelVoice, ControlValue, Pitch};
use tutti_ump::{Address, Group, Message, Ump, sysex7};
use tutti_units::{Losses, Normalized, RoundFrom, Semitones};
use tutti_universal_sysex::controller_destination_setting::{self, ControlSource};
use tutti_universal_sysex::tuning::{KeyTable, Name, NoSuchTuning};
use tutti_universal_sysex::{Addressed, Recipient, Universal, universal};

use crate::channel::{PERCUSSION_BANK, Role};
use crate::receiver::{self as general_midi, Config};
use crate::system_message::Status;
use tutti_universal_sysex::controller_destination_setting::{ControlChange, Ranges};

/// The notes that a message reaches, as the zones decide.
pub use tutti_mpe::receiver::Scope;

/// Something you are asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<Id> {
    /// What the General MIDI 2 receiver says: start, move, release or stop a note, or news of the
    /// channels in no zone.
    ///
    /// It says no channel pitch and no retune for a zone's channels and notes. Those are
    /// [`Expression`](Self::Expression)'s.
    GeneralMidi(tutti_midi_receiver::Event<Id>),
    /// A channel changed between melody and drums, so its Program Changes pick from the other
    /// sounds.
    Role {
        /// The channel.
        channel: MidiChannel,
        /// Its new role.
        role: Role,
    },
    /// The device was reset by a GM System message, or by a System Reset. A
    /// [`SoundOff`](tutti_midi_receiver::Event::SoundOff) for each channel comes before it.
    ///
    /// Mute every sound, tails too, without a click, within
    /// [`RESET_DEADLINE`](crate::system_message::RESET_DEADLINE). The receiver has already
    /// forgotten every note, pedal and controller, so read every channel's pitch and level again.
    Reset(Status),
    /// A new value for one note of a zone, a [`NoteEvent::Control`].
    ///
    /// It is the note's [pitch](NoteControl::Pitch), the whole of it, its
    /// [pressure](NoteControl::Pressure), or its third dimension, as the registered Per-Note
    /// Controller Sound Controller 5. A note that no event has given a value has its key's pitch,
    /// no pressure and a centred third dimension.
    Expression(NoteEvent<Id>),
}

/// What a channel message did.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Received<'a, Id> {
    /// The note that a Note On started or a Note Off ended, or `None` if it was about no note.
    pub note: Option<Id>,
    /// The channels that the message reaches, or `None` when the zones have a receiver ignore it.
    ///
    /// If you read a message yourself, such as a Program Change, apply it to these channels: those
    /// of the zone for [`Scope::Zone`], and the one it arrived on for [`Scope::Member`] and
    /// [`Scope::Conventional`].
    pub scope: Option<Scope>,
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

/// The number of MIDI Channels.
const CHANNELS: usize = 16;

/// What the two receivers said during one call, copied out of them before it is read.
#[derive(Debug)]
struct InnerEvents<Id> {
    general_midi: Vec<tutti_midi_receiver::Event<Id>>,
    zones: Vec<mpe::Event<Id>>,
}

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
/// assert_eq!(receiver.pitch(1), None);
/// ```
#[derive(Debug)]
pub struct Receiver<Id, L = Zones> {
    group: Group,
    general_midi: general_midi::Receiver<Id>,
    zones: mpe::Receiver<Id, L>,
    /// The zones the instrument configured, which [`reset`](Self::reset) returns to.
    initialized_layout: Option<L>,
    inner_events: InnerEvents<Id>,
    out: Vec<Event<Id>>,
    /// The channels the call in progress read its message for, and what it changed on them.
    channels: Set<MidiChannel>,
    changed: ItemSet,
    parameters: Set<MidiChannel>,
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
fn is_channel_pitch<Id>(event: &tutti_midi_receiver::Event<Id>) -> bool {
    matches!(event, tutti_midi_receiver::Event::ChannelPitch { .. })
}

/// Whether `event` is a note's Stop.
fn is_stop<Id>(event: tutti_midi_receiver::Event<Id>) -> bool {
    matches!(
        event,
        tutti_midi_receiver::Event::Note(midi1::Event::Stop(_))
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
        let routed_timbre = is_routed(general_midi, channel, ControllerNumber::SOUND_CONTROLLER_5)
            .then(|| zones.routed_position(id))
            .flatten();
        let pressure = Normalized::round_from(expression.pressure);
        own - lower.pitch_control(channel)
            + pitch_control_at(general_midi, channel, pressure.get(), routed_timbre)
    });
    Some(own.map_or(expression.pitch, |own| {
        Pitch::from(const { NoteNumber::new(0).unwrap() }).offset_by(own + bend)
    }))
}

/// The parts of the pitch of note `id` of a zone. The zone combines what bends it into
/// [`NotePitch::per_note_bend`], so [`NotePitch::channel_bend`] is 0; what tunes its Channel
/// stays apart, without the Pitch Control its routings add, which is by note here.
fn zone_parts<Id: Copy + Eq, L: Layout>(
    general_midi: &general_midi::Receiver<Id>,
    zones: &mpe::Receiver<Id, L>,
    id: Id,
) -> Option<NotePitch> {
    let total = zone_pitch(general_midi, zones, id)?.to_semitones();
    let lower = general_midi.universal_receiver().channel_voice_receiver();
    let none = Semitones::new(0.0);
    let (key, channel_tuning) = match (lower.note_pitch(id), sounding(general_midi, id)) {
        (Some(own), Some((channel, _))) => {
            (own.key, own.channel_tuning - lower.pitch_control(channel))
        }
        _ => (total, none),
    };
    Some(NotePitch {
        key,
        per_note_bend: total - key - channel_tuning,
        channel_tuning,
        channel_bend: none,
    })
}

/// The [`NoteControl::Pitch`] of a note of `parts`.
fn pitch_control(parts: NotePitch) -> NoteControl {
    NoteControl::Pitch {
        key: parts.key,
        per_note_bend: parts.per_note_bend,
    }
}

/// What the routes of `channel` add to its pitch with `pressure`, the routed controller at
/// `position` where one is given.
fn pitch_control_at<Id: Copy + Eq>(
    general_midi: &general_midi::Receiver<Id>,
    channel: MidiChannel,
    pressure: f64,
    position: Option<ControlValue>,
) -> Semitones {
    general_midi
        .universal_receiver()
        .controller_destinations(channel)
        .pitch_offset(Normalized::clamped(pressure), position)
}

/// Whether `controller`, or the MSB it is the LSB of, is the one `channel` routes.
fn is_routed<Id: Copy + Eq>(
    general_midi: &general_midi::Receiver<Id>,
    channel: MidiChannel,
    controller: ControllerNumber,
) -> bool {
    general_midi
        .universal_receiver()
        .controller_destinations(channel)
        .control_change
        .and_then(|routed| ControllerNumber::new(routed.controller.get()))
        .is_some_and(|routed| controller == routed || routed.lsb() == Some(controller))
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
        2 * config.chase_messages() + mpe::Receiver::<u8, Zones>::CHASE_MESSAGES + routing::MESSAGES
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
    /// assert!(receiver.zones().layout().is_none());
    /// ```
    #[must_use]
    pub fn new(group: Group, config: Config) -> Self {
        let kept = config.kept_notes();
        Self {
            group,
            general_midi: general_midi::Receiver::new(group, config),
            zones: mpe::Receiver::new(group, kept),
            initialized_layout: None,
            channels: Set::EMPTY,
            changed: ItemSet::EMPTY,
            parameters: Set::EMPTY,
            inner_events: InnerEvents {
                general_midi: Vec::with_capacity(Self::max_events(&config)),
                zones: Vec::with_capacity(mpe::Receiver::<Id, L>::max_events(kept)),
            },
            out: Vec::with_capacity(Self::max_events(&config)),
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
        self
    }

    /// Returns the most events that one call of a receiver built with `config` can report.
    ///
    /// It is the General MIDI 2 receiver's figure ([`Config::max_events`]), plus what a Manager
    /// Channel's message adds by being read on each channel of its zone and, for each note, the
    /// values of its zone. Size a buffer with it if you copy events out.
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

    /// Takes `layout` as the zones: what an MPE Profile enabled, what your application set, or
    /// `None` for no zone.
    ///
    /// See [`mpe::Receiver::set_layout`].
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
    /// assert!(!receiver.set_layout(None).is_empty());
    /// ```
    pub fn set_layout(&mut self, layout: Option<L>) -> &[Event<Id>] {
        self.begin();
        let events = self.zones.set_layout(layout);
        self.inner_events.zones.extend_from_slice(events);
        self.apply_zone_events();
        &self.out
    }

    /// Turns a MIDI 1.0 message of `channel` into MIDI 2.0, ready for [`receive`](Self::receive).
    ///
    /// A Data Increment or Decrement of RPN 0 on a channel of a zone steps the zone's sensitivity.
    /// See [`general_midi::Receiver::translate`](crate::receiver::Receiver::translate).
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        if let midi1_voice::Message::ControlChange { controller, .. } = message
            && self
                .general_midi
                .universal_receiver()
                .selected_registered(channel)
                == Some(Rpn::PITCH_BEND_SENSITIVITY)
            && let Some(voice) = self.zones.sensitivity_after_step(channel, controller)
        {
            return Some(voice);
        }
        self.general_midi.translate(channel, message)
    }

    /// Reads one channel message, and says what to do.
    ///
    /// A Note On starts the note `id`. `choose` is as in
    /// [`general_midi::Receiver::receive`](crate::receiver::Receiver::receive). The
    /// [module page](self) says what a channel of a zone does.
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
            channels: self.channels,
            changed: self.changed,
            parameters: self.parameters,
        }
    }

    /// Reads one system message for this device, as
    /// [`general_midi::Receiver::receive_universal`](crate::receiver::Receiver::receive_universal)
    /// does.
    ///
    /// A tuning message moves the notes of a zone as any others.
    ///
    /// # Examples
    ///
    /// See the example on
    /// [`general_midi::Receiver::receive_universal`](crate::receiver::Receiver::receive_universal).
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
        let reply = self.general_midi.receive_universal(heard);
        let reset = self.report_general_midi().status;
        if reset {
            self.out.push(Event::Reset(self.general_midi.status()));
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

    /// Returns the pitch that note `id` sounds at, as a note number with fractions.
    ///
    /// For a note of a zone, the pitch bends of its channels are included. It is `None` for a note
    /// this receiver keeps no pitch of.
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
    /// let key = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive(MidiChannel::new(1).unwrap(), on, 1, |_| None);
    /// assert_eq!(receiver.pitch(1), Some(Semitones::new(60.0)));
    /// ```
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

    /// Returns the values of note `id` of a zone, or `None` for a note of no zone.
    ///
    /// Its pitch is as [`pitch`](Self::pitch) says it.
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
    /// let key = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive(MidiChannel::new(1).unwrap(), on, 1, |_| None);
    /// assert!(receiver.expression(1).is_some());
    /// assert!(receiver.expression(2).is_none());
    /// ```
    #[must_use]
    pub fn expression(&self, id: Id) -> Option<NoteExpression> {
        let mut expression = self.zones.expression(id)?;
        expression.pitch = zone_pitch(&self.general_midi, &self.zones, id)?;
        Some(expression)
    }

    /// Returns the routed Control Change of the channel of note `id` of a zone, with where it is
    /// for that note, or `None` if the channel routes none.
    ///
    /// For CC 74, the position is the Member Channel's and Manager Channel's combined, as the third
    /// dimension is. For any other controller, it is the channel's. What it adds to the pitch is in
    /// [`pitch`](Self::pitch) already, and the other effects are your instrument's.
    /// [`controller_destinations`](tutti_universal_sysex::receiver::Receiver::controller_destinations) gives the
    /// ranges, but on a zone's channel not where CC 74 is, which is by note.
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
    /// let key = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    /// receiver.receive(MidiChannel::new(1).unwrap(), on, 1, |_| None);
    /// assert_eq!(receiver.routed_control(1), None);
    /// ```
    #[must_use]
    pub fn routed_control(&self, id: Id) -> Option<ControlChange> {
        let (channel, _) = sounding(&self.general_midi, id)?;
        let position = self.zones.routed_position(id)?;
        let mut routed = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel)
            .control_change?;
        if routed.controller.get() == ControllerNumber::SOUND_CONTROLLER_5.get() {
            routed.position = position;
        }
        Some(routed)
    }

    /// Returns the General MIDI 2 receiver: the notes, pedals, controllers, tuning and Master
    /// settings.
    #[must_use]
    pub fn general_midi(&self) -> &general_midi::Receiver<Id> {
        &self.general_midi
    }

    /// Returns the MPE receiver: the zones and what their channels were told of a note's values.
    #[must_use]
    pub fn zones(&self) -> &mpe::Receiver<Id, L> {
        &self.zones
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
        self.zones.release(id);
    }

    /// Ends the sound of note `id` at once by a rule of your own.
    ///
    /// See [`general_midi::Receiver::stop`](crate::receiver::Receiver::stop).
    pub fn stop(&mut self, id: Id) {
        self.general_midi.stop(id);
        self.zones.end(id);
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
        // A zone's Channels have no Mono return, so its key counts as up.
        self.zones.release(id);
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
        self.zones.end(id);
    }

    /// Turns off every voice of every channel, as for an input that went quiet (General MIDI 2
    /// section 5.1).
    ///
    /// See [`general_midi::Receiver::turn_voices_off`](crate::receiver::Receiver::turn_voices_off)
    /// and [`active_sensing::Monitor`](tutti_midi1::active_sensing::Monitor).
    pub fn turn_voices_off(&mut self) -> &[Event<Id>] {
        self.begin();
        self.zones.turn_voices_off();
        self.general_midi.turn_voices_off();
        self.report_general_midi();
        &self.out
    }

    /// Forgets every note, key and pedal position, and keeps everything else.
    pub fn forget_notes(&mut self) {
        self.general_midi.forget_notes();
        self.zones.forget_notes();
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
    /// The events are a Stop for every sounding note, a SoundOff for each channel, then
    /// [`Event::Reset`] of
    /// [`Status::Initialized`], then what the returned zones do to their channels.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::Event;
    /// use tutti_general_midi::system_message::Status;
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
    /// let events = receiver.system_reset();
    /// assert!(events.contains(&Event::Reset(Status::Initialized)));
    /// ```
    pub fn system_reset(&mut self) -> &[Event<Id>] {
        self.begin();
        // Off and on again, so that nothing of the zones in force is taken over.
        let events = self.zones.system_reset();
        self.inner_events.zones.extend_from_slice(events);
        self.stop_zone_notes();
        for channel in MidiChannel::all() {
            self.general_midi.clear_channel(channel);
            while let Some(event) = self.general_midi.next_event() {
                if is_stop(event) {
                    self.out.push(Event::GeneralMidi(event));
                }
            }
        }
        // Every channel's sounds are over.
        self.general_midi.reset();
        while let Some(event) = self.general_midi.next_event() {
            self.out.push(Event::GeneralMidi(event));
        }
        let _ = self.general_midi.take_changes();
        self.out.push(Event::Reset(Status::Initialized));
        self.inner_events.zones.clear();
        let events = self.zones.set_layout(self.initialized_layout);
        self.inner_events.zones.extend_from_slice(events);
        self.apply_zone_events();
        &self.out
    }

    /// Does [`system_reset`](Self::system_reset) and drops the events, for when you start your own
    /// sound anew.
    ///
    /// A GM System message leaves the zones; this returns them to the initial ones.
    pub fn reset(&mut self) {
        self.system_reset();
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
        self.general_midi.set_table(bank, program, table)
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
        self.zones.chase_configuration(&mut emit);
        if self.zones.layout().is_none() {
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
        self.zones.chase_kept_timbre(&mut emit);
        self.chase_routes(&mut emit);
        self.zones.chase_controls(&mut emit);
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
                if !matches!(voice, ChannelVoice::ControlChange { controller, .. }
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

    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel> {
        self.zones.layout()?.manager_of(channel)
    }

    /// Gives the start of the zone note `id` the zone's parts and pressure, which the General
    /// MIDI 2 receiver does not know, in place of the values told after it.
    fn start_in_zone(&mut self, id: Id) {
        let Some(pitch) = zone_parts(&self.general_midi, &self.zones, id) else {
            return;
        };
        let pressure = self
            .zones
            .expression(id)
            .map_or(ControlValue::MIN, |expression| expression.pressure);
        self.out.retain_mut(|event| match event {
            Event::Expression(NoteEvent::Control {
                id: told,
                control: NoteControl::Pitch { .. } | NoteControl::Pressure(_),
                ..
            }) => *told != id,
            Event::GeneralMidi(tutti_midi_receiver::Event::Note(
                midi1::Event::Start(note)
                | midi1::Event::Retarget { to: note, .. }
                | midi1::Event::Retrigger { to: note, .. },
            )) => {
                if note.id == id {
                    note.data.pitch = pitch;
                    note.data.pressure = pressure;
                }
                true
            }
            _ => true,
        });
    }

    fn begin(&mut self) {
        self.channels = Set::EMPTY;
        self.changed = ItemSet::EMPTY;
        self.parameters = Set::EMPTY;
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
        self.start_in_zone(id);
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
        let note = self.general_midi.receive(channel, message, id, choose);
        let changes = self.report_general_midi().universal.base;
        self.channels |= changes.channels;
        self.changed |= changes.items;
        self.parameters |= changes.parameters;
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
                self.general_midi.reset_controllers(member);
                self.report_general_midi();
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
                self.general_midi.clear_channel(channel);
                self.report_general_midi();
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
        self.general_midi.copy_channel(manager, channel);
        self.report_general_midi();
        let routed = is_routed(
            &self.general_midi,
            channel,
            ControllerNumber::SOUND_CONTROLLER_5,
        );
        // The Channel has no note yet, so there is nothing to tell.
        self.zones.route_timbre(channel, routed);
    }

    /// A Channel of a zone is a Melody Channel, polyphonic under the zone's own mode.
    fn make_zone_channel(&mut self, channel: MidiChannel) {
        self.general_midi.set_role(channel, Role::Melody);
        self.report_general_midi();
        self.general_midi.set_mono(channel, false);
        self.report_general_midi();
    }

    /// The notes the zones stopped go in the General MIDI 2 receiver too.
    fn stop_zone_notes(&mut self) {
        for &event in &self.inner_events.zones {
            if let mpe::Event::Stop(id) = event {
                // Both, so that nothing of it is left: its key counts as up.
                self.general_midi.release(id);
                self.general_midi.end(id);
                let stop = tutti_midi_receiver::Event::Note(midi1::Event::Stop(id));
                self.out.push(Event::GeneralMidi(stop));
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
                NoteControl::Pitch { .. } => self.report_pitch(id, note),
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
            let routing = self
                .general_midi
                .universal_receiver()
                .controller_destinations(channel);
            routing.channel_pressure.pitch_offset() != Semitones::new(0.0)
        })
    }

    /// Whether what the zones said has note `id`'s pitch among it.
    fn zones_told_pitch(&self, id: Id) -> bool {
        self.inner_events.zones.iter().any(|event| {
            matches!(event, mpe::Event::Note(NoteEvent::Control {
                id: told,
                control: NoteControl::Pitch { .. },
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
            let bends = is_routed(
                &self.general_midi,
                channel,
                ControllerNumber::SOUND_CONTROLLER_5,
            ) && self
                .general_midi
                .universal_receiver()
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
        let routing = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel);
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
        self.general_midi.receive_universal(Addressed {
            device_id,
            message: Universal::RealTime(message),
        });
        let _ = self.general_midi.take_changes();
        self.inner_events.general_midi.clear();
        // The notes' pitches are told below, from their own values.
        while let Some(event) = self.general_midi.next_event() {
            if !is_channel_pitch(&event) {
                self.inner_events.general_midi.push(event);
            }
        }
        self.report_general_midi_events();
        let routed = is_routed(
            &self.general_midi,
            channel,
            ControllerNumber::SOUND_CONTROLLER_5,
        );
        self.inner_events.zones.clear();
        let events = self.zones.route_timbre(channel, routed);
        self.inner_events.zones.extend_from_slice(events);
        self.report_zone_events();
        if bent || self.has_pitch_control(channel) {
            self.report_channel(channel);
        }
    }

    fn report_pitch(&mut self, id: Id, note: NoteNumber) {
        if let Some(parts) = zone_parts(&self.general_midi, &self.zones, id) {
            let control = pitch_control(parts);
            self.out
                .push(Event::Expression(NoteEvent::Control { id, note, control }));
        }
    }

    /// Reports what the General MIDI 2 receiver said, with what it says of the pitch of a
    /// zone's Channels and notes as each note's own, and takes note of the sounds it ended.
    /// Reports what the last call of the General MIDI 2 receiver said, the roles it changed
    /// first, and returns what it changed.
    fn report_general_midi(&mut self) -> general_midi::Changes {
        let changes = self.general_midi.take_changes();
        // A reset says itself what it returned.
        let roles = if changes.status {
            Set::EMPTY
        } else {
            changes.roles
        };
        for channel in roles {
            let role = self.general_midi.role(channel);
            self.out.push(Event::Role { channel, role });
        }
        self.inner_events.general_midi.clear();
        while let Some(event) = self.general_midi.next_event() {
            self.inner_events.general_midi.push(event);
        }
        self.report_general_midi_events();
        changes
    }

    fn report_general_midi_events(&mut self) {
        for index in 0..self.inner_events.general_midi.len() {
            let event = self.inner_events.general_midi[index];
            match event {
                tutti_midi_receiver::Event::ChannelPitch {
                    channel,
                    channel_tuning,
                    ..
                } if self.manager_of(channel).is_some() => {
                    // The zone's bends are each note's own.
                    let lower = self
                        .general_midi
                        .universal_receiver()
                        .channel_voice_receiver();
                    let tuning = channel_tuning - lower.pitch_control(channel);
                    self.out.push(Event::GeneralMidi(
                        tutti_midi_receiver::Event::ChannelPitch {
                            channel,
                            channel_tuning: tuning,
                            channel_bend: Semitones::new(0.0),
                        },
                    ));
                    self.report_channel(channel);
                }
                tutti_midi_receiver::Event::Retune { id, .. } if self.is_zone_note(id) => {
                    self.report_sounding(id);
                }
                // A zone's notes take their values from the zone.
                tutti_midi_receiver::Event::PerNote(
                    NoteEvent::Control { id, .. } | NoteEvent::Cleared { id, .. },
                ) if self.is_zone_note(id) => {}
                tutti_midi_receiver::Event::Note(note) => {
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
                && let Some(parts) = zone_parts(&self.general_midi, &self.zones, id)
            {
                let control = pitch_control(parts);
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
            channels: Set::EMPTY,
            changed: ItemSet::EMPTY,
            parameters: Set::EMPTY,
            inner_events: InnerEvents {
                general_midi: Vec::with_capacity(self.inner_events.general_midi.capacity()),
                zones: Vec::with_capacity(self.inner_events.zones.capacity()),
            },
            out: Vec::with_capacity(self.out.capacity()),
        }
    }
}
