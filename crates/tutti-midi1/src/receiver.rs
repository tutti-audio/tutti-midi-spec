//! Keeping track of which notes should be sounding, on all 16 channels.
//!
//! [`Receiver`] reads Note On, Note Off and Control Change, and answers with [`Event`]s: start this
//! note, release that one. It follows the pedals, the all-off messages, the modes, legato and
//! portamento (MIDI 1.0 Detailed Specification 4.2.1, with RP-015).
//!
//! It owns no voice (the part of a synthesizer that makes one note's sound), takes no time and
//! never waits. You name each note with your own id, unique among the notes it keeps. Voices,
//! layers, stealing and which keys cut each other are yours.
//!
//! # Examples
//!
//! The pedal keeps a note after its key is released:
//!
//! ```
//! use core::num::NonZeroUsize;
//! use tutti_midi1::channel_voice::NoteNumber;
//! use tutti_midi1::control_change::ControllerNumber;
//! use tutti_midi1::receiver::{Config, Event, Receiver};
//! use tutti_midi1::{MidiChannel, U7};
//!
//! let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
//! let (channel, key) = (MidiChannel::MIN, NoteNumber::new(60).unwrap());
//! let velocity = U7::new(100).unwrap();
//!
//! // Press the pedal, play note 1, lift the key: nothing is released yet.
//! receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MAX);
//! receiver.note_on(channel, key, velocity, 1);
//! let ended = receiver.note_off(channel, key, velocity, |mut keys| keys.next_back().map(|k| k.id));
//! assert_eq!(ended.note, Some(1));
//! assert_eq!(ended.events, []);
//!
//! // Lift the pedal: now release it, and tell the receiver when the sound has ended.
//! let events = receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MIN);
//! assert_eq!(events, [Event::Release { id: 1, data: Some(velocity) }]);
//! receiver.end(1);
//! ```
//!
//! # What it keeps
//!
//! - **Keys down**, on each channel, in the order they were struck. A Note Off ends one strike, the
//!   oldest (p. A-4: a transmitter sends one for each Note On). A Note On with velocity 0 is a Note
//!   Off (p. 10).
//! - **The pedals.** The sustain pedal (controller 64, p. A-5) and sostenuto (66) keep notes
//!   sounding after their Note Off, as [`holds::Holds`](crate::holds::Holds) does.
//! - **The all-off messages.** All Notes Off (123) releases, so the pedal still keeps a note. All
//!   Sound Off (120) stops at once (p. 25; [`Stop`](crate::control_change::Stop)).
//! - **Sounds no note rule reaches**, such as a [fading](Receiver::stop_fading) note or the `from` of a
//!   [`Event::Retarget`] or [`Event::Retrigger`]. All Sound Off stops them too, until you call
//!   [`end`](Receiver::end).
//! - **The modes.** The Omni and Poly or Mono switches of [`channel_mode::Receiver`] (pp. 20 to
//!   24). Each mode message the receiver takes also does All Notes Off (p. 20).
//! - **Legato Footswitch** (controller 68, p. 14), **Portamento On/Off** (65) and **Portamento
//!   Control** (84, p. 16).
//!
//! Reset All Controllers (121, RP-015) returns the sustain pedal, sostenuto, soft, Hold 2 and
//! Portamento On/Off to off. Keys that are down stay down. The Legato Footswitch and a waiting
//! Portamento Control, which RP-015 does not name, stay as they are.
//!
//! Hold 2 (69) and the soft pedal (67) are only kept as positions
//! ([`is_hold_2_down`](Receiver::is_hold_2_down), [`is_soft_down`](Receiver::is_soft_down)): what
//! they do to a sound is your instrument's business (p. A-5). The soft pedal is on from 64 (General
//! MIDI 2 section 3.3.10) and starts off.
//!
//! # Mono
//!
//! A Mono channel (Mode 2 or 4, or any channel while the Legato Footswitch is down) sounds one note
//! at a time. A new Note On takes the sound over:
//!
//! - [`Event::Retarget`], with no new attack, if a key was still down (p. 22: the pitch moves and
//!   the envelopes run on);
//! - else [`Event::Retrigger`].
//!
//! [`Overlap::Retrigger`] makes overlapped notes attack anew, but not while the footswitch is down.
//! A key still down under the sounding one stays in the channel's keys.
//!
//! When the sounding key goes up and others are down, the specification leaves open what sounds
//! next, so [`note_off`](Receiver::note_off) asks you.
//!
//! # Sixteen instruments or one
//!
//! With [`BasicChannels::Each`], the default, it is sixteen instruments, each on a channel of its
//! own (p. 6). Each is in Poly or in Mono, and Omni is not available: an Omni message does All
//! Notes Off and leaves the mode as it is (p. 23). A Mono Mode On with M of 0 or 1 puts the
//! channel in Mono. M of 2 or more asks for channels that are other instruments', and is ignored,
//! All Notes Off included (p. 23).
//!
//! With [`BasicChannels::One`] it is one [`Instrument`] on a Basic Channel N, with all four
//! modes. Mode messages are read on N (p. 20).
//!
//! While Omni is on it reads every channel's voice messages as N's (p. 21). It then ignores All
//! Notes Off (p. 24) and Reset All Controllers (p. 25). Events name N. M is ignored (p. 23).
//!
//! In Omni Off, Poly it reads N alone.
//!
//! # Mode 4
//!
//! In Omni Off, Mono (Mode 4) the instrument reads the channels N to N+M-1, up to 16, each with a
//! voice of its own: its notes, pedals and switches are kept apart, and its events name it. Voice
//! `k` of p. 22 is channel N+k-1. M of 0 is one channel for each voice, and M above the voices is
//! cut to them. All Notes Off, Reset All Controllers and All Sound Off on one of these channels
//! act on it alone (pp. 24 and 25); a mode message on N ends the notes of all of them.
//!
//! An instrument without Mode 4 ([`Mode4::Alternate`], [`Mode4::Ignored`]) either takes an
//! alternate mode or ignores the request (p. 23). With the alternate, it plays in Omni On, Mono
//! if M is 1 and in Omni On, Poly else. The mode asked for is still kept, flag by flag: an Omni
//! Off changes nothing, and a Poly message leads to Omni Off, Poly.
//! [`mode`](Receiver::mode) says the mode it plays in, [`mode_settings`](Receiver::mode_settings)
//! the mode asked for, and [`is_fallen_back`](Receiver::is_fallen_back) whether they differ.
//!
//! # Velocity
//!
//! The velocity type `V` is yours and is only carried along: [`U7`] for MIDI 1.0, or a wider type
//! for MIDI 2.0, where a Note On of any velocity starts a note.
//!
//! # Building on it
//!
//! Pitch, pressure, per-note controllers, tuning, General MIDI and MPE are separate layers. They
//! know each note by your id:
//!
//! - **MIDI 2.0:** use the velocity type `V`. [`Received::note`] is the strike a Note Off ended,
//!   for per-note state under the same id. Read [`keys_down`](Receiver::keys_down) before an All
//!   Notes Off to list the keys it will lift.
//! - **Tuning:** [`sounding_notes`](Receiver::sounding_notes) lists the notes a change may retune.
//!   [`Event::Retarget`] and [`Event::Retrigger`] say when a sound changes key.
//! - **A channel that ignores a message** (a General MIDI Rhythm Channel): do not pass it on. For a
//!   note that takes no Note Off, call [`release`](Receiver::release), then
//!   [`end`](Receiver::end) when its sound is over.
//! - **MPE:** [`note_on`](Receiver::note_on), [`note_off`](Receiver::note_off) and
//!   [`control_change`](Receiver::control_change) keep the notes of a Zone, with a Zone-wide pedal
//!   passed once for each channel.
//!
//! # Capacity
//!
//! [`Receiver::new`] sizes it, and nothing allocates after that. A note started when it is full
//! takes the place of the oldest released note, else of the oldest note, which is then told to
//! stop if it sounds, and counted in [`losses`](Receiver::losses).
//!
//! It keeps as many faded and taken-over sounds again. Call [`end`](Receiver::end) when such a
//! sound ends: the `id` you [stopped fading](Receiver::stop_fading), and the `from` of a [`Event::Retarget`] or
//! [`Event::Retrigger`]. Past that many the oldest is forgotten, All Sound Off no longer names it,
//! and it is counted in [`losses`](Receiver::losses).

use alloc::vec::Vec;
use core::convert::Infallible;
use core::num::NonZeroUsize;

use tutti_units::Losses;

use crate::channel_mode::{self, Mode, NumberOfChannels};
use crate::channel_voice::{self, NoteNumber};
use crate::control_change::ControllerNumber;
use crate::holds::{Holds, SostenutoPedal};
use crate::{MidiChannel, U7};

/// Which channels a device takes mode messages on (MIDI's *Basic Channels*, pp. 20 and 21).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BasicChannels {
    /// Sixteen instruments, each on a channel of its own, in Mode 3 (Poly), or Mode 4 when
    /// `mono`. Omni is not available.
    Each {
        /// Whether each channel starts in Mono.
        mono: bool,
    },
    /// One instrument with one Basic Channel.
    One(Instrument),
}

/// An instrument with one Basic Channel.
///
/// # Examples
///
/// A guitar synthesizer of six voices on channels 1 to 6:
///
/// ```
/// use tutti_midi1::MidiChannel;
/// use tutti_midi1::channel_mode::{Mode, NumberOfChannels};
/// use tutti_midi1::receiver::{Instrument, Mode4};
///
/// let six = NumberOfChannels::new(6).unwrap();
/// let guitar = Instrument::new(MidiChannel::MIN)
///     .with_mode(Mode::OmniOffMono)
///     .with_mode_4(Mode4::Voices(six));
/// assert_eq!(guitar.channel, MidiChannel::MIN);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Instrument {
    /// Its Basic Channel.
    pub channel: MidiChannel,
    /// Its mode at power-up.
    pub mode: Mode,
    /// What it does when asked for Mode 4.
    pub mode_4: Mode4,
}

impl Instrument {
    /// Returns the instrument p. 21 recommends on `channel`: at power-up in Omni On, Poly, with
    /// Mode 4 for as many as 16 voices. See [`Instrument`] for an example.
    #[must_use]
    pub const fn new(channel: MidiChannel) -> Self {
        Self {
            channel,
            mode: Mode::OmniOnPoly,
            mode_4: Mode4::Voices(NumberOfChannels::NUMBER_OF_VOICES),
        }
    }

    /// Sets the mode at power-up. See [`Instrument`] for an example.
    ///
    /// In Mode 4 it reads a channel for each voice. An instrument without Mode 4 takes this
    /// as the request a Mono Mode On with M of 0 makes.
    #[must_use]
    pub const fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// Sets what it does when asked for Mode 4. See [`Instrument`] for an example.
    #[must_use]
    pub const fn with_mode_4(mut self, mode_4: Mode4) -> Self {
        self.mode_4 = mode_4;
        self
    }
}

/// What an [`Instrument`] does when asked for Mode 4, Omni Off and Mono.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode4 {
    /// It has Mode 4, with this many voices.
    /// [`NUMBER_OF_VOICES`](NumberOfChannels::NUMBER_OF_VOICES), 0, is 16.
    Voices(NumberOfChannels),
    /// It has not, and ignores a message that asks for it (p. 23).
    Ignored,
    /// It has not, and takes an alternate mode, as p. 23 recommends: Omni On, Mono when M is 1,
    /// else Omni On, Poly.
    #[default]
    Alternate,
}

/// The mode flags of p. 23, which keep what was asked for: of each of sixteen instruments, or
/// of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Modes {
    Each([channel_mode::Receiver; 16]),
    One {
        flags: channel_mode::Receiver,
        mode_4: Mode4,
    },
}

impl Modes {
    /// The flags at power-up.
    fn new(basic_channels: BasicChannels) -> Self {
        match basic_channels {
            BasicChannels::Each { mono } => {
                let mode = if mono {
                    Mode::OmniOffMono
                } else {
                    Mode::OmniOffPoly
                };
                let first = channel_mode::Receiver::new(MidiChannel::MIN, mode);
                let mut modes = [first; 16];
                for (modes, channel) in modes.iter_mut().zip(MidiChannel::all()) {
                    *modes = channel_mode::Receiver::new(channel, mode);
                }
                Self::Each(modes)
            }
            BasicChannels::One(Instrument {
                channel,
                mode,
                mode_4,
            }) => {
                let mode = match (mode, mode_4) {
                    (Mode::OmniOffMono, Mode4::Ignored) => Mode::OmniOffPoly,
                    (mode, _) => mode,
                };
                let mut flags = channel_mode::Receiver::new(channel, mode);
                if mode == Mode::OmniOffMono {
                    flags.receive(
                        channel,
                        ControllerNumber::MONO_MODE_ON,
                        NumberOfChannels::NUMBER_OF_VOICES.to_data_byte(),
                    );
                }
                Self::One { flags, mode_4 }
            }
        }
    }
}

/// The mode an instrument with `mode_4` plays in with these flags.
fn in_use(flags: &channel_mode::Receiver, mode_4: Mode4) -> Mode {
    match (flags.mode(), mode_4) {
        (Mode::OmniOffMono, Mode4::Alternate | Mode4::Ignored) => {
            if flags.channels().get() == 1 {
                Mode::OmniOnMono
            } else {
                Mode::OmniOnPoly
            }
        }
        (mode, _) => mode,
    }
}

/// The pedals and switches a [`Receiver`] keeps the position of, CC 64 to 69.
///
/// Where an instrument is stopped or silenced apart from a message, these are the positions to
/// lift, each with a Control Change of 0: the damper pedal (64), the Portamento switch (65),
/// Sostenuto (66), the soft pedal (67), the Legato Footswitch (68) and Hold 2 (69).
///
/// # Examples
///
/// ```
/// # use core::num::NonZeroUsize;
/// use tutti_midi1::receiver::{Config, Receiver, SWITCH_CONTROLLERS};
/// use tutti_midi1::{MidiChannel, U7};
///
/// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::MIN));
/// let channel = MidiChannel::MIN;
/// for controller in SWITCH_CONTROLLERS {
///     receiver.control_change(channel, controller, U7::MAX);
/// }
/// assert!(receiver.is_damper_down(channel) && receiver.is_legato_on(channel));
/// for controller in SWITCH_CONTROLLERS {
///     receiver.control_change(channel, controller, U7::MIN);
/// }
/// assert!(!receiver.is_damper_down(channel) && !receiver.is_legato_on(channel));
/// ```
pub const SWITCH_CONTROLLERS: [ControllerNumber; 6] = [
    ControllerNumber::DAMPER_PEDAL,
    ControllerNumber::PORTAMENTO_ON_OFF,
    ControllerNumber::SOSTENUTO,
    ControllerNumber::SOFT_PEDAL,
    ControllerNumber::LEGATO_FOOTSWITCH,
    ControllerNumber::HOLD_2,
];

/// What a Mono channel does with a Note On that comes while a key is down.
///
/// # Examples
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_midi1::receiver::{Config, Overlap};
///
/// let config = Config::new(NonZeroUsize::new(8).unwrap());
/// assert_eq!(config.mono_overlap, Overlap::Legato);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Overlap {
    /// Move the sound to the new note with no new attack (p. 22).
    #[default]
    Legato,
    /// Attack anew, for an instrument that wants that. The Legato Footswitch is legato all the
    /// same.
    Retrigger,
}

/// What a [`Receiver`] makes of the pedals, switches and Channel Mode messages: Control Changes
/// 64 to 69, 84 and 120 to 127.
///
/// # Examples
///
/// An instrument with pedal rules of its own ends its notes itself:
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_midi1::control_change::ControllerNumber;
/// use tutti_midi1::receiver::{Config, Event, PedalsAndModes, Receiver};
/// use tutti_midi1::{MidiChannel, U7};
///
/// let notes = NonZeroUsize::new(8).unwrap();
/// let config = Config::new(notes).with_pedals_and_modes(PedalsAndModes::Keep);
/// let mut receiver = Receiver::<u32>::new(config);
/// let (channel, note) = (MidiChannel::MIN, NoteNumber::new(60).unwrap());
/// receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MAX);
/// receiver.note_on(channel, note, U7::MAX, 1);
/// let events = receiver.note_off(channel, note, U7::MIN, |_| None).events;
/// assert!(matches!(events, [Event::Release { id: 1, .. }]));
/// assert!(!receiver.is_damper_down(channel));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PedalsAndModes {
    /// They act on the notes and the modes, as MIDI 1.0 says.
    #[default]
    Apply,
    /// They move no note and no mode: you act on them yourself, and end notes with
    /// [`release`](Receiver::release) and [`stop`](Receiver::stop). What you call, such as
    /// [`turn_voices_off`](Receiver::turn_voices_off), acts as ever.
    Keep,
}

/// How a [`Receiver`] is set up.
///
/// # Examples
///
/// Room for 32 notes, with each channel starting in Mono:
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_midi1::receiver::{BasicChannels, Config, Overlap};
///
/// let config = Config::new(NonZeroUsize::new(32).unwrap())
///     .with_basic_channels(BasicChannels::Each { mono: true })
///     .with_mono_overlap(Overlap::Retrigger)
///     .with_sostenuto(false);
/// assert_eq!(config.notes.get(), 32);
/// assert!(!config.sostenuto);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Config {
    /// The most notes it keeps: those whose key is down and those that sound.
    pub notes: NonZeroUsize,
    /// Its Basic Channels.
    pub basic_channels: BasicChannels,
    /// What a Mono channel does with an overlapped note.
    pub mono_overlap: Overlap,
    /// Whether the sostenuto pedal (controller 66) keeps notes. It has no meaning under
    /// [`PedalsAndModes::Keep`].
    pub sostenuto: bool,
    /// Whether the pedals and mode messages act on the notes.
    pub pedals_and_modes: PedalsAndModes,
}

impl Config {
    /// Creates a configuration with room for `notes` notes.
    ///
    /// Every channel starts in Mode 3 (Poly), overlapped notes are legato, and sostenuto is on. See
    /// [`Config`] for an example.
    #[must_use]
    pub const fn new(notes: NonZeroUsize) -> Self {
        Self {
            notes,
            basic_channels: BasicChannels::Each { mono: false },
            mono_overlap: Overlap::Legato,
            sostenuto: true,
            pedals_and_modes: PedalsAndModes::Apply,
        }
    }

    /// Sets the Basic Channels. See [`Config`] for an example.
    #[must_use]
    pub const fn with_basic_channels(mut self, basic_channels: BasicChannels) -> Self {
        self.basic_channels = basic_channels;
        self
    }

    /// Sets what a Mono channel does with an overlapped note. See [`Config`] for an example.
    #[must_use]
    pub const fn with_mono_overlap(mut self, mono_overlap: Overlap) -> Self {
        self.mono_overlap = mono_overlap;
        self
    }

    /// Sets whether the sostenuto pedal keeps notes. See [`Config`] for an example.
    #[must_use]
    pub const fn with_sostenuto(mut self, sostenuto: bool) -> Self {
        self.sostenuto = sostenuto;
        self
    }

    /// Sets whether the pedals and mode messages act on the notes. See [`PedalsAndModes`] for an
    /// example.
    #[must_use]
    pub const fn with_pedals_and_modes(mut self, pedals_and_modes: PedalsAndModes) -> Self {
        self.pedals_and_modes = pedals_and_modes;
        self
    }

    /// Returns the most events one call of the receiver can report.
    ///
    /// That is two for every note: an All Sound Off that stops every note and every faded or
    /// taken-over sound, or a start and an eviction. Size a copy buffer with it.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::receiver::Config;
    ///
    /// assert_eq!(Config::new(NonZeroUsize::new(16).unwrap()).max_events(), 34);
    /// ```
    #[must_use]
    pub const fn max_events(&self) -> usize {
        2 * self.notes.get() + 2
    }
}

/// A note that is given a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Note<Id, V = U7> {
    /// Your id of the strike.
    pub id: Id,
    /// Its channel: the Basic Channel when Omni is on.
    pub channel: MidiChannel,
    /// Its key.
    pub key: NoteNumber,
    /// What your note carries. This module's receiver gives the velocity it was struck with.
    pub data: V,
    /// The note its pitch glides from, if any.
    ///
    /// It is the Portamento Control's source note, or with Portamento On the key the sound leaves
    /// (p. 16). How fast it glides is your instrument's business.
    pub glide_from: Option<NoteNumber>,
    /// The key a Portamento Control (CC 84) named for this strike (p. 16), the struck key among
    /// them. It is `None` without one, and for a note returned to.
    ///
    /// [`glide_from`](Self::glide_from) is where the pitch glides from. This says which sounding
    /// note the control named, for an instrument that moves that note's own voice, a releasing
    /// one too.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::receiver::{Config, Event, Receiver};
    /// use tutti_midi1::{MidiChannel, U7};
    ///
    /// let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// let c4 = NoteNumber::new(60).unwrap();
    /// let source = U7::new(60).unwrap();
    /// receiver.control_change(MidiChannel::MIN, ControllerNumber::PORTAMENTO_CONTROL, source);
    /// let struck = receiver.note_on(MidiChannel::MIN, c4, U7::MAX, 1).events;
    /// let [Event::Start(note)] = struck else { panic!("{struck:?}") };
    /// // There is nowhere to glide from, but the control named the key.
    /// assert_eq!((note.glide_from, note.portamento_source), (None, Some(c4)));
    /// ```
    pub portamento_source: Option<NoteNumber>,
}

/// What you are to do.
///
/// `V` is what a note that starts carries, and `R` what a release carries. A receiver that says
/// more of a start than of a release gives them two types; this module's receiver gives both
/// one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event<Id, V = U7, R = V> {
    /// Sound a new note.
    Start(Note<Id, V>),
    /// Move the sound of `from` to the note `to` with no new attack.
    ///
    /// This is legato (pp. 14 and 22) or a Portamento Control's source note (p. 16). `from` takes
    /// no note rule afterwards, but All Sound Off stops what it sounded until you call
    /// [`end`](Receiver::end). You must, once nothing of `from` sounds. Several events may name one
    /// `to`.
    Retarget {
        /// The note that had the sound.
        from: Id,
        /// The note that has it now.
        to: Note<Id, V>,
    },
    /// The note `to` takes over from `from` with a new attack: a Mono channel's next note.
    ///
    /// `from` takes no note rule afterwards. What it sounded may still be fading, and All Sound Off
    /// stops it until you call [`end`](Receiver::end). You must, once nothing of `from` sounds.
    Retrigger {
        /// The note that had the sound.
        from: Id,
        /// The note that has it now.
        to: Note<Id, V>,
    },
    /// Release the note: let it fade out.
    Release {
        /// The note.
        id: Id,
        /// What its Note Off carries, or `None` if it had none (All Notes Off). This module's
        /// receiver gives the release velocity.
        data: Option<R>,
    },
    /// Silence the note at once (All Sound Off, or a full receiver). The receiver has forgotten it.
    Stop(Id),
    /// The pedal caught a fading note ([`Receiver::recapture`]): return it to its sustain.
    Recapture(Id),
}

/// What a Note On or Note Off did.
#[derive(Debug, PartialEq)]
pub struct Received<'a, Id, V = U7> {
    /// The strike that was started or ended.
    ///
    /// It is `None` if the message was for no note: a channel the receiver does not read, or a key
    /// that is not down.
    pub note: Option<Id>,
    /// What to do, in order.
    pub events: &'a [Event<Id, V>],
}

/// A key that is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyDown<Id, V = U7> {
    /// Your id of the strike.
    pub id: Id,
    /// Its key.
    pub key: NoteNumber,
    /// How hard it was struck.
    pub velocity: V,
}

#[derive(Clone, Copy, Debug)]
struct Entry<Id, V> {
    id: Id,
    channel: MidiChannel,
    key: NoteNumber,
    velocity: V,
    holds: Holds,
    released: bool,
    /// Whether no Note Off ends it ([`Receiver::ignore_note_off`]).
    deaf: bool,
    /// Whether it has a sound. A key under a Mono Channel's sounding one has none.
    sounding: bool,
    /// The release velocity of its Note Off, for the release a pedal lets through.
    off_velocity: Option<V>,
}

impl<Id: Copy, V: Copy> Entry<Id, V> {
    /// Whether its key is down, so a Note Off can end it.
    fn is_down(&self) -> bool {
        !self.released && self.holds.is_key_down()
    }

    /// Whether nothing is left of it: no sound, and no key that a Note Off could end.
    fn is_gone(&self) -> bool {
        !self.sounding && (self.deaf || !self.is_down())
    }

    /// Releases it if `is_let_go` says its holds are gone.
    fn release_when(&mut self, is_let_go: impl FnOnce(&mut Holds) -> bool) -> Option<Event<Id, V>> {
        if self.released || !self.sounding || !is_let_go(&mut self.holds) {
            return None;
        }
        self.released = true;
        Some(Event::Release {
            id: self.id,
            data: self.off_velocity,
        })
    }
}

/// An iterator over the keys that are down on a channel, in the order they were struck.
///
/// It is made by [`Receiver::keys_down`], and passed to the `choose` argument of
/// [`Receiver::note_off`].
#[derive(Clone, Debug)]
pub struct KeysDown<'a, Id, V = U7> {
    entries: core::slice::Iter<'a, Entry<Id, V>>,
    channel: MidiChannel,
    /// Whether only the keys with no sound are listed.
    silent: bool,
}

impl<Id: Copy, V: Copy> KeysDown<'_, Id, V> {
    fn lists(channel: MidiChannel, silent: bool, entry: &Entry<Id, V>) -> Option<KeyDown<Id, V>> {
        (entry.channel == channel && entry.is_down() && !(silent && entry.sounding)).then_some(
            KeyDown {
                id: entry.id,
                key: entry.key,
                velocity: entry.velocity,
            },
        )
    }
}

impl<Id: Copy, V: Copy> Iterator for KeysDown<'_, Id, V> {
    type Item = KeyDown<Id, V>;

    fn next(&mut self) -> Option<Self::Item> {
        let (channel, silent) = (self.channel, self.silent);
        self.entries
            .by_ref()
            .find_map(|entry| Self::lists(channel, silent, entry))
    }
}

impl<Id: Copy, V: Copy> core::iter::FusedIterator for KeysDown<'_, Id, V> {}

impl<Id: Copy, V: Copy> DoubleEndedIterator for KeysDown<'_, Id, V> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let (channel, silent) = (self.channel, self.silent);
        core::iter::from_fn(|| self.entries.next_back())
            .find_map(|entry| Self::lists(channel, silent, entry))
    }
}

/// What a Channel has been told apart from its notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Channel<Id> {
    damper: bool,
    sostenuto: SostenutoPedal,
    soft: bool,
    hold_2: bool,
    portamento: bool,
    legato: bool,
    /// The pending Portamento Control's source note.
    source: Option<NoteNumber>,
    /// The key last given the sound.
    last_key: Option<NoteNumber>,
    /// The note last given the sound.
    current: Option<Id>,
}

impl<Id> Channel<Id> {
    fn new() -> Self {
        Self {
            damper: false,
            sostenuto: SostenutoPedal::default(),
            soft: false,
            hold_2: false,
            portamento: false,
            legato: false,
            source: None,
            last_key: None,
            current: None,
        }
    }

    /// This Channel with `current` as the note last given the sound.
    fn with_current<J>(self, current: Option<J>) -> Channel<J> {
        let Self {
            damper,
            sostenuto,
            soft,
            hold_2,
            portamento,
            legato,
            source,
            last_key,
            current: _,
        } = self;
        Channel {
            damper,
            sostenuto,
            soft,
            hold_2,
            portamento,
            legato,
            source,
            last_key,
            current,
        }
    }
}

/// The mode asked of a channel and where its next glide starts from.
///
/// Read it with [`Receiver::mode_settings`] and write it with [`Receiver::set_mode_settings`], to
/// save a channel's setup or give it to another channel.
///
/// # Examples
///
/// A channel is asked for one note at a time, and the settings say so:
///
/// ```
/// # use core::num::NonZeroUsize;
/// use tutti_midi1::control_change::ControllerNumber;
/// use tutti_midi1::receiver::{Config, Receiver};
/// use tutti_midi1::{MidiChannel, U7};
///
/// let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
/// let channel = MidiChannel::MIN;
/// assert_eq!(receiver.mode_settings(channel).mono, None);
///
/// receiver.control_change(channel, ControllerNumber::MONO_MODE_ON, U7::new(1).unwrap());
/// let settings = receiver.mode_settings(channel);
/// assert_eq!(settings.mono.map(|channels| channels.get()), Some(1));
/// assert!(!settings.omni);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModeSettings {
    /// The Omni flag: on, the channel plays what arrives on any channel.
    pub omni: bool,
    /// The number of channels asked for by Mono Mode On, or `None` in Poly.
    pub mono: Option<NumberOfChannels>,
    /// The key the next note glides from, as Portamento Control (CC 84) gave it.
    pub source: Option<NoteNumber>,
}

/// The settings of a [`Receiver`] that outlive its notes, saved by
/// [`checkpoint`](Receiver::checkpoint).
///
/// That is each channel's mode, pedals and switches, its waiting Portamento Control and the key
/// last given the sound. Its size is fixed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Checkpoint {
    modes: Modes,
    channels: [Channel<Infallible>; 16],
}

/// The notes of one MIDI stream, on all 16 channels.
///
/// `Id` is your name for each note and `V` its velocity type. The [module page](self) says what it
/// keeps and how it behaves.
///
/// # Examples
///
/// A key press asks you to start a note:
///
/// ```
/// # use core::num::NonZeroUsize;
/// # use tutti_midi1::channel_voice::NoteNumber;
/// # use tutti_midi1::control_change::ControllerNumber;
/// # use tutti_midi1::receiver::{Config, Event, Receiver};
/// # use tutti_midi1::{MidiChannel, U7};
/// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
/// # let channel = MidiChannel::MIN;
/// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
/// # let velocity = U7::new(100).unwrap();
/// let played = receiver.note_on(channel, c4, velocity, 1);
/// assert_eq!(played.note, Some(1));
/// assert!(matches!(played.events, [Event::Start(_)]));
/// ```
#[derive(Debug)]
pub struct Receiver<Id, V = U7> {
    config: Config,
    modes: Modes,
    channels: [Channel<Id>; 16],
    /// The notes, oldest first. Its length never passes `config.notes`.
    notes: Vec<Entry<Id, V>>,
    /// The faded and taken-over sounds not yet ended, oldest first, each with its Channel. Its
    /// length never passes `config.notes`.
    tails: Vec<(Id, MidiChannel)>,
    losses: Losses,
    out: Vec<Event<Id, V>>,
}

impl<Id: Copy, V: Copy> Clone for Receiver<Id, V> {
    /// A copy with the same room as the original, so that a later message does not allocate.
    fn clone(&self) -> Self {
        let mut notes = Vec::with_capacity(self.config.notes.get());
        notes.extend_from_slice(&self.notes);
        let mut tails = Vec::with_capacity(self.config.notes.get());
        tails.extend_from_slice(&self.tails);
        Self {
            config: self.config,
            modes: self.modes,
            channels: self.channels,
            notes,
            tails,
            losses: self.losses,
            out: Vec::with_capacity(self.config.max_events()),
        }
    }
}

impl<Id: Copy + Eq, V: Copy> Receiver<Id, V> {
    /// Creates a receiver with room for `config.notes` notes.
    ///
    /// This allocates, and nothing else does. See [`Receiver`] for an example.
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self {
            config,
            modes: Modes::new(config.basic_channels),
            channels: [Channel::new(); 16],
            notes: Vec::with_capacity(config.notes.get()),
            tails: Vec::with_capacity(config.notes.get()),
            losses: Losses::ZERO,
            out: Vec::with_capacity(config.max_events()),
        }
    }

    /// Returns the configuration it was made with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
    }

    /// Reads a Note On of `key` on `channel`, as your strike `id`.
    ///
    /// Any velocity starts a note: a MIDI 1.0 Note On at velocity 0 is a Note Off, which
    /// [`receive`](Self::receive) reads.
    ///
    /// # Examples
    ///
    /// See [`Receiver`]. A Mono channel moves its sound instead of starting a second note:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.control_change(channel, ControllerNumber::MONO_MODE_ON, U7::MIN);
    /// receiver.note_on(channel, c4, velocity, 1);
    /// let played = receiver.note_on(channel, e4, velocity, 2);
    /// assert!(matches!(played.events, [Event::Retarget { from: 1, .. }]));
    /// ```
    pub fn note_on(
        &mut self,
        channel: MidiChannel,
        key: NoteNumber,
        velocity: V,
        id: Id,
    ) -> Received<'_, Id, V> {
        self.out.clear();
        let taken = self.voice_channel(channel).map(|channel| {
            self.strike(channel, key, velocity, id);
            id
        });
        Received {
            note: taken,
            events: &self.out,
        }
    }

    /// Reads a Note Off of `key` on `channel`, ending the oldest strike of that key that is down.
    ///
    /// If that note is the one sounding on a Mono channel and other keys are down with no sound,
    /// `choose` is asked which sounds next. `None` releases the note as usual. A last-note
    /// instrument takes `keys.next_back()`: the specification does not say which key returns.
    ///
    /// # Examples
    ///
    /// Releasing the upper note of a legato line returns to the lower one:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.control_change(channel, ControllerNumber::MONO_MODE_ON, U7::MIN);
    /// receiver.note_on(channel, c4, velocity, 1);
    /// receiver.note_on(channel, e4, velocity, 2);
    ///
    /// let lifted = receiver.note_off(channel, e4, velocity, |mut keys| keys.next_back().map(|k| k.id));
    /// assert_eq!(lifted.note, Some(2));
    /// assert!(matches!(lifted.events, [Event::Retarget { from: 2, .. }]));
    /// ```
    pub fn note_off(
        &mut self,
        channel: MidiChannel,
        key: NoteNumber,
        velocity: V,
        choose: impl FnOnce(KeysDown<'_, Id, V>) -> Option<Id>,
    ) -> Received<'_, Id, V> {
        self.out.clear();
        let ended = self
            .voice_channel(channel)
            .and_then(|channel| self.lift(channel, key, velocity, choose));
        Received {
            note: ended,
            events: &self.out,
        }
    }

    /// Reads a Control Change of `controller` at `value` on `channel`.
    ///
    /// It reads the pedals, the switches, Portamento Control, Reset All Controllers and the Channel
    /// Mode messages. Every other controller changes no note.
    ///
    /// # Examples
    ///
    /// All Sound Off stops every note:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// let events = receiver.control_change(channel, ControllerNumber::ALL_SOUND_OFF, U7::MIN);
    /// assert_eq!(events, [Event::Stop(1)]);
    /// ```
    pub fn control_change(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: U7,
    ) -> &[Event<Id, V>] {
        self.out.clear();
        if let Some(channel) = self.control_channel(channel, controller) {
            self.control(channel, controller, value);
        }
        &self.out
    }

    /// Ends note `id` by your own rule, such as a key struck again that replaces it.
    ///
    /// No pedal keeps it, its key counts as up, and the sustain pedal never catches it again. It
    /// still sounds until [`end`](Self::end), so a Portamento Control may name it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// receiver.release(1);
    /// assert_eq!(receiver.keys_down(channel).count(), 0);
    /// assert_eq!(receiver.sounding_notes().count(), 1);
    /// ```
    pub fn release(&mut self, id: Id) {
        if let Some(entry) = self.notes.iter_mut().find(|entry| entry.id == id) {
            entry.released = true;
        }
        self.notes.retain(|entry| !entry.is_gone());
    }

    /// Ends the sound of note `id` at once by your own rule, such as a voice you take for
    /// another note.
    ///
    /// Its key counts as up and no pedal keeps it, but on a Mono Channel the key stays down,
    /// to be returned to. There is no sound left, so there is no [`end`](Self::end) to call.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::receiver::{Config, Receiver};
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_midi1::{MidiChannel, U7};
    ///
    /// let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// let channel = MidiChannel::MIN;
    /// let c4 = NoteNumber::new(60).unwrap();
    /// receiver.note_on(channel, c4, U7::MAX, 1);
    /// receiver.stop(1);
    /// assert_eq!(receiver.keys_down(channel).count(), 0);
    /// assert_eq!(receiver.sounding_notes().count(), 0);
    /// ```
    pub fn stop(&mut self, id: Id) {
        self.release_unless_mono(id);
        self.end(id);
    }

    /// Takes note `id` from the note rules while its sound fades by your own rule.
    ///
    /// The note rules no longer see it, as after [`stop`](Self::stop), so no later note takes
    /// it over, no pedal keeps it and no Portamento Control moves it; on a Mono Channel its
    /// key stays down, to be returned to. All Sound Off still stops it until you call
    /// [`end`](Self::end), which you must when the sound ends.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::receiver::{Config, Event, Receiver};
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::{MidiChannel, U7};
    ///
    /// let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// let channel = MidiChannel::MIN;
    /// let c4 = NoteNumber::new(60).unwrap();
    /// receiver.note_on(channel, c4, U7::MAX, 1);
    /// receiver.stop_fading(1);
    /// assert_eq!(receiver.sounding_notes().count(), 0);
    ///
    /// let events = receiver.control_change(channel, ControllerNumber::ALL_SOUND_OFF, U7::MIN);
    /// assert_eq!(events, [Event::Stop(1)]);
    /// ```
    pub fn stop_fading(&mut self, id: Id) {
        self.release_unless_mono(id);
        let fading = self
            .notes
            .iter_mut()
            .find(|entry| entry.id == id && entry.sounding)
            .map(|entry| {
                entry.sounding = false;
                entry.channel
            });
        if let Some(channel) = fading {
            self.keep_tail(id, channel);
            self.notes.retain(|entry| !entry.is_gone());
        }
    }

    /// Releases note `id` where no key of it can be returned to.
    fn release_unless_mono(&mut self, id: Id) {
        let channel = self
            .notes
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.channel);
        if channel.is_some_and(|channel| !self.is_mono(channel)) {
            self.release(id);
        }
    }

    /// Records that the sound of note `id` has ended: its voices are gone.
    ///
    /// A key that is still down stays down, with no sound.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// receiver.end(1);
    /// assert_eq!(receiver.sounding_notes().count(), 0);
    /// assert_eq!(receiver.keys_down(channel).count(), 1);
    /// ```
    pub fn end(&mut self, id: Id) {
        self.tails.retain(|&(tail, _)| tail != id);
        if let Some(entry) = self.notes.iter_mut().find(|entry| entry.id == id) {
            entry.sounding = false;
        }
        self.notes.retain(|entry| !entry.is_gone());
    }

    /// Lets the sustain pedal of `channel` catch its fading notes again.
    ///
    /// Some instruments do this when the pedal is pressed just after the keys are let go (General
    /// MIDI 2 section 3.3.7). MIDI 1.0 has no such rule, so a Control Change does not do it. Call
    /// this after the Control Change that pressed the pedal. It does nothing while the pedal is up,
    /// or for a note you [released](Self::release).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// receiver.note_off(channel, c4, velocity, |_| None);
    /// receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MAX);
    /// assert_eq!(receiver.recapture(channel), [Event::Recapture(1)]);
    /// ```
    pub fn recapture(&mut self, channel: MidiChannel) -> &[Event<Id, V>] {
        self.out.clear();
        if let Some(channel) = self.voice_channel(channel)
            && self.state(channel).damper
        {
            for entry in &mut self.notes {
                if entry.channel == channel && entry.sounding && entry.holds.redamp() {
                    entry.released = false;
                    self.out.push(Event::Recapture(entry.id));
                }
            }
        }
        &self.out
    }

    /// Makes no Note Off end note `id` from here on.
    ///
    /// A Note Off for its key ends another strike, or none. All Notes Off, the pedals and the other
    /// all-off messages act on it as before, and once its sound [ends](Self::end) nothing is left
    /// of it. Use it for a channel that ignores Note Off, as a General MIDI Rhythm Channel does.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// receiver.ignore_note_off(1);
    /// let lifted = receiver.note_off(channel, c4, velocity, |_| None);
    /// assert_eq!(lifted.note, None);
    /// ```
    pub fn ignore_note_off(&mut self, id: Id) {
        if let Some(entry) = self.notes.iter_mut().find(|entry| entry.id == id) {
            entry.deaf = true;
        }
    }

    /// Returns the mode asked of `channel` and where its next glide starts from.
    ///
    /// The mode is that of the channel's Basic Channel, flag by flag as asked: an instrument
    /// without Mode 4 plays in another one ([`mode`](Self::mode)). See [`ModeSettings`] for an example.
    #[must_use]
    pub fn mode_settings(&self, channel: MidiChannel) -> ModeSettings {
        let mode = self.flags(channel);
        ModeSettings {
            omni: mode.mode().is_omni_on(),
            mono: matches!(mode.mode(), Mode::OmniOnMono | Mode::OmniOffMono)
                .then_some(mode.channels()),
            source: self.state(channel).source,
        }
    }

    /// Returns [`mode_settings`](Self::mode_settings) as the instrument plays them: the flags of
    /// the [mode in use](Self::mode), and in Mono the number of channels it reads voice messages
    /// on.
    ///
    /// That number is 1 with Omni on. With Omni off it is M cut to the voices of
    /// [`Mode4::Voices`] and to the channels from the Basic Channel up, where 0 asks for as many
    /// as that. A report of what the instrument is doing states these; a copy of its setup is made
    /// from [`mode_settings`](Self::mode_settings).
    ///
    /// # Examples
    ///
    /// An instrument with 4 voices asked for 7 channels:
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::receiver::{BasicChannels, Config, Instrument, Mode4, Receiver};
    /// use tutti_midi1::channel_mode::NumberOfChannels;
    /// use tutti_midi1::{MidiChannel, U7};
    ///
    /// let four = NumberOfChannels::new(4).unwrap();
    /// let one = Instrument::new(MidiChannel::MIN).with_mode_4(Mode4::Voices(four));
    /// let config = Config::new(NonZeroUsize::new(8).unwrap())
    ///     .with_basic_channels(BasicChannels::One(one));
    /// let mut receiver = Receiver::<u32>::new(config);
    /// let first = MidiChannel::MIN;
    /// receiver.control_change(first, ControllerNumber::OMNI_MODE_OFF, U7::MIN);
    /// receiver.control_change(first, ControllerNumber::MONO_MODE_ON, U7::new(7).unwrap());
    ///
    /// assert_eq!(receiver.mode_settings(first).mono.map(|m| m.get()), Some(7));
    /// assert_eq!(receiver.mode_settings_in_use(first).mono, Some(four));
    /// ```
    #[must_use]
    pub fn mode_settings_in_use(&self, channel: MidiChannel) -> ModeSettings {
        let mode = self.mode(channel);
        let mono = matches!(mode, Mode::OmniOnMono | Mode::OmniOffMono).then(|| {
            let voices = MidiChannel::all()
                .filter(|&channel| self.is_voice_channel(channel))
                .count();
            // No voice channels: a channel of its own, or Omni on.
            const ONE: NumberOfChannels = NumberOfChannels::new(1).unwrap();
            u8::try_from(voices)
                .ok()
                .filter(|&voices| voices > 0)
                .and_then(NumberOfChannels::new)
                .unwrap_or(ONE)
        });
        ModeSettings {
            omni: mode.is_omni_on(),
            mono,
            source: self.state(channel).source,
        }
    }

    /// Writes the mode and glide source of `channel`, and returns what that did to its notes.
    ///
    /// A change of mode releases the channel's notes, as a mode message does. Omni is applied
    /// only under [`BasicChannels::One`], the one setup in which a message can change it.
    ///
    /// # Examples
    ///
    /// Putting a channel in Mono releases the note sounding on it:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_midi1::receiver::{Config, Event, Receiver};
    /// use tutti_midi1::{MidiChannel, U7};
    ///
    /// let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// let channel = MidiChannel::MIN;
    /// receiver.note_on(channel, NoteNumber::new(60).unwrap(), U7::new(100).unwrap(), 1);
    ///
    /// let mut settings = receiver.mode_settings(channel);
    /// settings.mono = tutti_midi1::channel_mode::NumberOfChannels::new(1);
    /// let events = receiver.set_mode_settings(channel, settings);
    /// assert_eq!(events, [Event::Release { id: 1, data: None }]);
    /// assert_eq!(receiver.mode_settings(channel), settings);
    /// ```
    pub fn set_mode_settings(
        &mut self,
        channel: MidiChannel,
        settings: ModeSettings,
    ) -> &[Event<Id, V>] {
        self.out.clear();
        self.write_mode_settings(channel, settings);
        &self.out
    }

    /// Gives `to` the pedals, mode and glide source of `from`, and returns what that did to the
    /// notes of `to`.
    ///
    /// Notes are not copied. A pedal that comes up on `to` releases what it kept sounding.
    ///
    /// # Examples
    ///
    /// The damper pedal pressed on one channel is down on the other after the copy:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::receiver::{Config, Receiver};
    /// use tutti_midi1::{MidiChannel, U7};
    ///
    /// let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// let (from, to) = (MidiChannel::new(0).unwrap(), MidiChannel::new(1).unwrap());
    /// receiver.control_change(from, ControllerNumber::DAMPER_PEDAL, U7::MAX);
    /// receiver.copy_channel(from, to);
    /// assert!(receiver.is_damper_down(to));
    /// ```
    pub fn copy_channel(&mut self, from: MidiChannel, to: MidiChannel) -> &[Event<Id, V>] {
        self.out.clear();
        let settings = self.mode_settings(from);
        let Channel {
            damper,
            sostenuto,
            soft,
            hold_2,
            portamento,
            legato,
            source: _,
            last_key: _,
            current: _,
        } = *self.state(from);
        self.set_damper(to, damper);
        self.set_sostenuto(to, sostenuto.is_down());
        let state = self.state_mut(to);
        state.soft = soft;
        state.hold_2 = hold_2;
        state.portamento = portamento;
        state.legato = legato;
        self.write_mode_settings(to, settings);
        &self.out
    }

    /// Turns off every voice of `channel`, as MIDI asks when Active Sensing stops (p. 32).
    ///
    /// The sustain and sostenuto pedals come up, and every note not yet released is released, one
    /// that takes no Note Off too, each as an [`Event::Release`] with no velocity. No key is down
    /// afterwards. The voices end as released ones do, and modes and switches stay. Unlike All
    /// Notes Off, which Omni On ignores, no mode changes what it does.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MAX);
    /// receiver.note_on(channel, c4, velocity, 1);
    /// assert_eq!(receiver.turn_voices_off(channel), [Event::Release { id: 1, data: None }]);
    /// assert!(!receiver.is_damper_down(channel));
    /// ```
    pub fn turn_voices_off(&mut self, channel: MidiChannel) -> &[Event<Id, V>] {
        self.out.clear();
        let state = self.state_mut(channel);
        state.damper = false;
        state.sostenuto = SostenutoPedal::default();
        state.current = None;
        for entry in &mut self.notes {
            if entry.channel != channel || entry.released {
                continue;
            }
            entry.released = true;
            if entry.sounding {
                self.out.push(Event::Release {
                    id: entry.id,
                    data: None,
                });
            }
        }
        self.notes.retain(|entry| !entry.is_gone());
        &self.out
    }

    /// Stops every note of `channel` and returns the channel to how [`new`](Self::new) made it.
    ///
    /// Its keys, pedals, switches, mode and Portamento Control are forgotten. Use it when a
    /// channel's job changes, as when an MPE zone takes or leaves it (M1-100 section 2.2.3): a
    /// Control Change cannot reach all of them. Each sounding note is an [`Event::Stop`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// assert_eq!(receiver.clear_channel(channel), [Event::Stop(1)]);
    /// assert_eq!(receiver.keys_down(channel).count(), 0);
    /// ```
    pub fn clear_channel(&mut self, channel: MidiChannel) -> &[Event<Id, V>] {
        self.out.clear();
        self.all_sound_off(channel);
        *self.state_mut(channel) = Channel::new();
        &self.out
    }

    /// Returns the settings that outlive the notes, to [`restore`](Self::restore) later.
    ///
    /// See [`restore`](Self::restore) for an example.
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        let Self {
            config: _,
            modes,
            channels,
            notes: _,
            tails: _,
            losses: _,
            out: _,
        } = self;
        Checkpoint {
            modes: *modes,
            channels: channels.map(|channel| channel.with_current(None)),
        }
    }

    /// Stops every note and puts each channel as it was when `checkpoint` was taken.
    ///
    /// Use it for a jump in what is being played. `checkpoint` must come from a receiver with the
    /// same [`Config`]. Each sounding note, and each sound still fading, is an [`Event::Stop`].
    /// [`losses`](Self::losses) stay. It does not allocate.
    ///
    /// # Examples
    ///
    /// Jumping back to where the pedal was down:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MAX);
    /// let saved = receiver.checkpoint();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MIN);
    ///
    /// assert_eq!(receiver.restore(&saved), [Event::Stop(1)]);
    /// assert!(receiver.is_damper_down(channel));
    /// ```
    pub fn restore(&mut self, checkpoint: &Checkpoint) -> &[Event<Id, V>] {
        self.out.clear();
        for channel in MidiChannel::all() {
            self.all_sound_off(channel);
        }
        let Checkpoint { modes, channels } = checkpoint;
        self.modes = *modes;
        self.channels = channels.map(|channel| channel.with_current(None));
        &self.out
    }

    /// Forgets every note, key and pedal position, and keeps the modes and switches.
    ///
    /// It reports no events.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.control_change(channel, ControllerNumber::MONO_MODE_ON, U7::MIN);
    /// receiver.note_on(channel, c4, velocity, 1);
    /// receiver.forget_notes();
    /// assert_eq!(receiver.keys_down(channel).count(), 0);
    /// assert!(receiver.is_mono(channel));
    /// ```
    pub fn forget_notes(&mut self) {
        self.notes.clear();
        self.tails.clear();
        for state in &mut self.channels {
            state.damper = false;
            state.sostenuto = SostenutoPedal::default();
            state.soft = false;
            state.current = None;
        }
    }

    /// Returns to the state [`new`](Self::new) gave, keeping [`losses`](Self::losses), and
    /// stops every note that sounds, faded and taken-over sounds too.
    ///
    /// This is a System Reset (`FF`, p. 33): the instrument returns to its power-up condition,
    /// with its voices off, every pedal and switch off and the modes it started in. For an
    /// [`Instrument::new`], as p. 21 recommends, that is Omni On, Poly; one configured to power up
    /// in another mode returns to that one.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_midi1::receiver::{Config, Event, Receiver};
    /// use tutti_midi1::{MidiChannel, U7};
    ///
    /// let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(8).unwrap()));
    /// receiver.note_on(MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::MAX, 1);
    /// assert_eq!(receiver.reset(), [Event::Stop(1)]);
    /// ```
    pub fn reset(&mut self) -> &[Event<Id, V>] {
        self.out.clear();
        for channel in MidiChannel::all() {
            self.all_sound_off(channel);
        }
        self.modes = Modes::new(self.config.basic_channels);
        self.channels = [Channel::new(); 16];
        &self.out
    }

    /// Returns the keys that are down on `channel`, in the order they were struck.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// receiver.note_on(channel, e4, velocity, 2);
    /// assert!(receiver.keys_down(channel).map(|key| key.id).eq([1, 2]));
    /// assert_eq!(receiver.keys_down(channel).next_back().map(|key| key.key), Some(e4));
    /// ```
    #[must_use]
    pub fn keys_down(&self, channel: MidiChannel) -> KeysDown<'_, Id, V> {
        KeysDown {
            entries: self.notes.iter(),
            channel,
            silent: false,
        }
    }

    /// Returns the notes that sound, fading ones too, oldest first, as `(id, channel, key)`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// assert!(receiver.sounding_notes().eq([(1, channel, c4)]));
    /// ```
    pub fn sounding_notes(&self) -> impl Iterator<Item = (Id, MidiChannel, NoteNumber)> {
        self.notes
            .iter()
            .filter(|entry| entry.sounding)
            .map(|entry| (entry.id, entry.channel, entry.key))
    }

    /// Returns the active notes, oldest first, each with its channel and the velocity it was
    /// struck with: a key that is down, also one with no sound on a Mono Channel, and a note a
    /// pedal keeps sounding after its Note Off. A note in its release is not active (M2-101
    /// 9.4).
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MAX);
    /// receiver.note_on(channel, e4, velocity, 2);
    /// receiver.note_off(channel, c4, velocity, |_| None);
    /// // The pedal keeps the first note.
    /// let active: Vec<_> = receiver.active_notes().map(|(_, key)| key.id).collect();
    /// assert_eq!(active, [1, 2]);
    /// ```
    pub fn active_notes(&self) -> impl Iterator<Item = (MidiChannel, KeyDown<Id, V>)> {
        self.notes
            .iter()
            .filter(|entry| !entry.released && (entry.sounding || entry.is_down()))
            .map(|entry| {
                let key = KeyDown {
                    id: entry.id,
                    key: entry.key,
                    velocity: entry.velocity,
                };
                (entry.channel, key)
            })
    }

    /// Returns what keeps note `id` open, or `None` if it is released or not kept.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.note_on(channel, c4, velocity, 1);
    /// assert!(receiver.holds(1).is_some_and(|holds| holds.is_key_down()));
    /// receiver.note_off(channel, c4, velocity, |_| None);
    /// assert_eq!(receiver.holds(1), None);
    /// ```
    #[must_use]
    pub fn holds(&self, id: Id) -> Option<Holds> {
        self.notes
            .iter()
            .find(|entry| entry.id == id && !entry.released)
            .map(|entry| entry.holds)
    }

    /// Returns the mode the instrument of `channel` plays in.
    ///
    /// It is the one the mode messages asked for, save for a Mode 4 the instrument has not: see
    /// [`is_fallen_back`](Self::is_fallen_back), which has an example.
    #[must_use]
    pub fn mode(&self, channel: MidiChannel) -> Mode {
        match &self.modes {
            Modes::Each(modes) => modes[channel.index()].mode(),
            Modes::One { flags, mode_4 } => in_use(flags, *mode_4),
        }
    }

    /// Returns `true` if Omni is on for the Basic Channel of `channel`.
    ///
    /// Its voice messages are then read from every channel (p. 21), and All Notes Off and Reset All
    /// Controllers are ignored (pp. 24 and 25). It is never `true` with [`BasicChannels::Each`].
    ///
    /// # Examples
    ///
    /// See [`voice_channel`](Self::voice_channel) for an example.
    #[must_use]
    pub fn is_omni_on(&self, channel: MidiChannel) -> bool {
        self.mode(channel).is_omni_on()
    }

    /// Returns `true` if the instrument of `channel` plays in an alternate mode because it was
    /// asked for a Mode 4 it has not ([`Mode4::Alternate`]).
    ///
    /// p. 23 asks a receiver that can to ignore the continuous controllers meanwhile, so that a
    /// bend meant for one voice does not move them all. This receiver keeps no continuous
    /// controller: a layer that does asks here.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::channel_mode::Mode;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::receiver::{BasicChannels, Config, Instrument, Mode4, Receiver};
    /// use tutti_midi1::{MidiChannel, U7};
    ///
    /// let one = Instrument::new(MidiChannel::MIN)
    ///     .with_mode(Mode::OmniOffPoly)
    ///     .with_mode_4(Mode4::Alternate);
    /// let config = Config::new(NonZeroUsize::new(8).unwrap())
    ///     .with_basic_channels(BasicChannels::One(one));
    /// let mut receiver = Receiver::<u32>::new(config);
    /// let two = U7::new(2).unwrap();
    /// receiver.control_change(MidiChannel::MIN, ControllerNumber::MONO_MODE_ON, two);
    /// assert!(receiver.is_fallen_back(MidiChannel::MIN));
    /// assert_eq!(receiver.mode(MidiChannel::MIN), Mode::OmniOnPoly);
    /// ```
    #[must_use]
    pub fn is_fallen_back(&self, channel: MidiChannel) -> bool {
        self.flags(channel).mode() != self.mode(channel)
    }

    /// Returns the channel a voice message on `channel` is read as, or `None` if it is not read.
    ///
    /// With [`BasicChannels::One`], that is the Basic Channel while Omni is on or the message is on
    /// it. Else it is `channel` itself. A layer that keeps state per channel beside the receiver
    /// keeps it for this one.
    ///
    /// # Examples
    ///
    /// One instrument with Omni on reads channel 6 as its own:
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::MidiChannel;
    /// use tutti_midi1::channel_mode::Mode;
    /// use tutti_midi1::receiver::{BasicChannels, Config, Instrument, Receiver};
    ///
    /// let basic = BasicChannels::One(Instrument::new(MidiChannel::MIN).with_mode(Mode::OmniOnPoly));
    /// let config = Config::new(NonZeroUsize::new(8).unwrap()).with_basic_channels(basic);
    /// let receiver = Receiver::<u32>::new(config);
    /// let six = MidiChannel::new(5).unwrap();
    ///
    /// assert!(receiver.is_omni_on(six));
    /// assert_eq!(receiver.voice_channel(six), Some(MidiChannel::MIN));
    /// ```
    #[must_use]
    pub fn voice_channel(&self, channel: MidiChannel) -> Option<MidiChannel> {
        match self.config.basic_channels {
            BasicChannels::Each { .. } => Some(channel),
            BasicChannels::One(Instrument { channel: basic, .. }) => {
                if self.is_omni_on(basic) {
                    Some(basic)
                } else {
                    (channel == basic || self.is_voice_channel(channel)).then_some(channel)
                }
            }
        }
    }

    /// Returns the channel a Control Change of `controller` on `channel` is read as, or `None`
    /// if it is not read.
    ///
    /// A Channel Mode message is read on the Basic Channel, whatever Omni says (p. 20); in Mode
    /// 4, All Sound Off, Reset All Controllers and All Notes Off are also read on each voice
    /// channel, for that channel (pp. 24 and 25). Any other controller is read as
    /// [`voice_channel`](Self::voice_channel) says.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::MidiChannel;
    /// use tutti_midi1::channel_mode::Mode;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::receiver::{BasicChannels, Config, Instrument, Receiver};
    ///
    /// let one = Instrument::new(MidiChannel::MIN).with_mode(Mode::OmniOffMono);
    /// let config = Config::new(NonZeroUsize::new(8).unwrap())
    ///     .with_basic_channels(BasicChannels::One(one));
    /// let receiver = Receiver::<u32>::new(config);
    /// let two = MidiChannel::new(1).unwrap();
    ///
    /// let all_off = ControllerNumber::ALL_NOTES_OFF;
    /// assert_eq!(receiver.control_channel(two, all_off), Some(two));
    /// assert_eq!(receiver.control_channel(two, ControllerNumber::POLY_MODE_ON), None);
    /// ```
    #[must_use]
    pub fn control_channel(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
    ) -> Option<MidiChannel> {
        if !controller.is_channel_mode() {
            return self.voice_channel(channel);
        }
        match self.config.basic_channels {
            BasicChannels::Each { .. } => Some(channel),
            BasicChannels::One(Instrument { channel: basic, .. }) => {
                let for_one_channel = matches!(
                    controller,
                    ControllerNumber::ALL_SOUND_OFF
                        | ControllerNumber::RESET_ALL_CONTROLLERS
                        | ControllerNumber::ALL_NOTES_OFF
                );
                (channel == basic || for_one_channel && self.is_voice_channel(channel))
                    .then_some(channel)
            }
        }
    }

    /// Whether `channel` is one of the channels N to N+M-1 of an instrument in Mode 4.
    fn is_voice_channel(&self, channel: MidiChannel) -> bool {
        let Modes::One {
            flags,
            mode_4: Mode4::Voices(voices),
        } = &self.modes
        else {
            return false;
        };
        if flags.mode() != Mode::OmniOffMono {
            return false;
        }
        // 0 is as many voices as there are channels, and M of 0 as many as the voices.
        let voices = match voices.get() {
            0 => 16,
            voices => voices,
        };
        let asked = match flags.channels().get() {
            0 => voices,
            asked => asked.min(voices),
        };
        channel
            .get()
            .checked_sub(flags.basic_channel().get())
            .is_some_and(|voice| voice < asked)
    }

    fn flags(&self, channel: MidiChannel) -> &channel_mode::Receiver {
        match &self.modes {
            Modes::Each(modes) => &modes[channel.index()],
            Modes::One { flags, .. } => flags,
        }
    }

    /// Returns the source note of a Portamento Control waiting for the next Note On, if any.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// let source = U7::new(60).unwrap();
    /// receiver.control_change(channel, ControllerNumber::PORTAMENTO_CONTROL, source);
    /// assert_eq!(receiver.portamento_source(channel), Some(c4));
    /// ```
    ///
    /// The strike that takes it names it in [`Note::portamento_source`].
    ///
    /// Under [`PedalsAndModes::Keep`] no message moves it: read controller 84 from what you sent.
    #[must_use]
    pub fn portamento_source(&self, channel: MidiChannel) -> Option<NoteNumber> {
        self.state(channel).source
    }

    /// Returns `true` if `channel` sounds one note: its mode is Mono, or the Legato Footswitch is
    /// down.
    ///
    /// See [`ModeSettings`] for how a channel is put in Mono.
    #[must_use]
    pub fn is_mono(&self, channel: MidiChannel) -> bool {
        self.state(channel).legato
            || matches!(self.mode(channel), Mode::OmniOnMono | Mode::OmniOffMono)
    }

    /// Returns `true` if the sustain (damper) pedal of `channel` keeps notes sounding: it is down.
    ///
    /// # Examples
    ///
    /// The switches, side by side:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MAX);
    /// assert!(receiver.is_damper_down(channel));
    /// assert!(!receiver.is_sostenuto_down(channel));
    /// assert!(!receiver.is_soft_down(channel));
    /// assert!(!receiver.is_hold_2_down(channel));
    /// assert!(!receiver.is_portamento_on(channel));
    /// assert!(!receiver.is_legato_on(channel));
    /// ```
    ///
    /// Under [`PedalsAndModes::Keep`] no message moves it: read the pedal's position from what you
    /// sent, or from the controller values of `tutti-midi-receiver`'s channel settings.
    #[must_use]
    pub fn is_damper_down(&self, channel: MidiChannel) -> bool {
        self.state(channel).damper
    }

    /// Returns `true` if the sostenuto pedal of `channel` keeps the notes it caught sounding: it is
    /// down.
    ///
    /// See [`is_damper_down`](Self::is_damper_down) for an example.
    ///
    /// Under [`PedalsAndModes::Keep`] no message moves it: read the pedal's position from what you
    /// sent, or from the controller values of `tutti-midi-receiver`'s channel settings.
    #[must_use]
    pub fn is_sostenuto_down(&self, channel: MidiChannel) -> bool {
        self.state(channel).sostenuto.is_down()
    }

    /// Returns `true` if the soft pedal (controller 67) of `channel` is down.
    ///
    /// A new note is then to be played softer, as your instrument does it (General MIDI 2 section
    /// 3.3.10). See [`is_damper_down`](Self::is_damper_down) for an example.
    ///
    /// Under [`PedalsAndModes::Keep`] no message moves it: read the pedal's position from what you
    /// sent, or from the controller values of `tutti-midi-receiver`'s channel settings.
    #[must_use]
    pub fn is_soft_down(&self, channel: MidiChannel) -> bool {
        self.state(channel).soft
    }

    /// Returns `true` if Hold 2 of `channel` keeps notes sounding: it is on. See
    /// [`is_damper_down`](Self::is_damper_down) for an example.
    ///
    /// Under [`PedalsAndModes::Keep`] no message moves it: read the pedal's position from what you
    /// sent, or from the controller values of `tutti-midi-receiver`'s channel settings.
    #[must_use]
    pub fn is_hold_2_down(&self, channel: MidiChannel) -> bool {
        self.state(channel).hold_2
    }

    /// Returns `true` if Portamento is on for `channel`. See
    /// [`is_damper_down`](Self::is_damper_down) for an example.
    ///
    /// Under [`PedalsAndModes::Keep`] no message moves it: read the pedal's position from what you
    /// sent, or from the controller values of `tutti-midi-receiver`'s channel settings.
    #[must_use]
    pub fn is_portamento_on(&self, channel: MidiChannel) -> bool {
        self.state(channel).portamento
    }

    /// Returns `true` if the Legato Footswitch of `channel` is down. See
    /// [`is_damper_down`](Self::is_damper_down) for an example.
    ///
    /// Under [`PedalsAndModes::Keep`] no message moves it: read the pedal's position from what you
    /// sent, or from the controller values of `tutti-midi-receiver`'s channel settings.
    #[must_use]
    pub fn is_legato_on(&self, channel: MidiChannel) -> bool {
        self.state(channel).legato
    }

    /// Returns how many notes and sounds were dropped for room.
    ///
    /// [`Losses::evicted`] counts a note dropped for a new one while its key was down or it was not
    /// yet released, and a faded or taken-over sound, never [ended](Self::end), forgotten for a
    /// newer one.
    ///
    /// # Examples
    ///
    /// A receiver with room for one note:
    ///
    /// ```
    /// use core::num::NonZeroUsize;
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_midi1::receiver::{Config, Event, Receiver};
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_units::Losses;
    ///
    /// let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(1).unwrap()));
    /// let c4 = NoteNumber::new(60).unwrap();
    /// receiver.note_on(MidiChannel::MIN, c4, U7::MAX, 1);
    /// let second = receiver.note_on(MidiChannel::MIN, c4, U7::MAX, 2);
    ///
    /// assert!(matches!(second.events, [Event::Stop(1), Event::Start(_)]));
    /// assert_eq!(receiver.losses(), Losses::evicted(1));
    /// ```
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.losses
    }

    fn state(&self, channel: MidiChannel) -> &Channel<Id> {
        &self.channels[channel.index()]
    }

    fn state_mut(&mut self, channel: MidiChannel) -> &mut Channel<Id> {
        &mut self.channels[channel.index()]
    }

    fn strike(&mut self, channel: MidiChannel, key: NoteNumber, velocity: V, id: Id) {
        let was_down = self.keys_down(channel).next().is_some();
        let state = self.state_mut(channel);
        let source = state.source.take();
        let previous = state.last_key.filter(|_| state.portamento);
        state.last_key = Some(key);
        let portamento = state.portamento;
        let legato = state.legato || self.config.mono_overlap == Overlap::Legato;
        let mono = self.is_mono(channel);
        let current = self.state(channel).current;
        self.state_mut(channel).current = Some(id);
        let note = |glide_from: Option<NoteNumber>| Note {
            id,
            channel,
            key,
            data: velocity,
            glide_from: glide_from.filter(|&from| from != key),
            portamento_source: source,
        };

        // Whether a move took a sostenuto latch with it.
        let mut latched = false;
        let mut moved = false;
        if mono {
            let sounds = |entry: &Entry<Id, V>| entry.channel == channel && entry.sounding;
            let from = self
                .notes
                .iter()
                .position(|entry| sounds(entry) && Some(entry.id) == current && !entry.released)
                .or_else(|| {
                    self.notes
                        .iter()
                        .rposition(|entry| sounds(entry) && !entry.released)
                })
                .or_else(|| self.notes.iter().rposition(sounds));
            if let Some(at) = from {
                let from = self.notes[at];
                // Legato moves a note that is still open; a Portamento Control moves one
                // that sounds its source note, releasing or not (p. 16).
                let attack = !(legato && was_down && !from.released || source == Some(from.key));
                self.notes[at].sounding = false;
                self.keep_tail(from.id, channel);
                moved = true;
                if attack {
                    self.out.push(Event::Retrigger {
                        from: from.id,
                        to: note(source.or(previous)),
                    });
                } else {
                    latched = !from.released && from.holds.is_caught_by_sostenuto();
                    self.out.push(Event::Retarget {
                        from: from.id,
                        to: note(source.or(portamento.then_some(from.key))),
                    });
                }
                // Any other note that still sounds goes.
                for entry in &mut self.notes {
                    if entry.channel == channel {
                        self.out.extend(entry.release_when(|_| true));
                    }
                }
            }
            // One strike of a key on a Mono Channel: a key struck again is not down twice.
            self.notes
                .retain(|entry| !(entry.channel == channel && entry.key == key && !entry.sounding));
        } else if let Some(from) = source {
            // A sounding note at the source note glides to the new one, and no new attack is
            // made (p. 16): the open ones, else the last releasing one.
            let names = |entry: &Entry<Id, V>| {
                entry.channel == channel && entry.key == from && entry.sounding
            };
            let open = self
                .notes
                .iter()
                .any(|entry| names(entry) && !entry.released);
            let tail = self.notes.iter().rposition(names);
            let Self {
                notes,
                tails,
                losses,
                out,
                ..
            } = self;
            for (at, entry) in notes.iter_mut().enumerate() {
                let is_source = names(entry)
                    && if open {
                        !entry.released
                    } else {
                        Some(at) == tail
                    };
                if is_source {
                    latched |= !entry.released && entry.holds.is_caught_by_sostenuto();
                    entry.sounding = false;
                    push_tail(tails, losses, entry.id, channel);
                    moved = true;
                    out.push(Event::Retarget {
                        from: entry.id,
                        to: note(source),
                    });
                }
            }
        }
        self.notes.retain(|entry| !entry.is_gone());
        if self.notes.len() == self.config.notes.get() {
            self.evict();
        }
        if !moved {
            self.out.push(Event::Start(note(source.or(previous))));
        }
        let mut holds = Holds::struck();
        if latched {
            holds.sostenuto_down();
        }
        // An id struck again is a note's, not a tail's.
        self.tails.retain(|&(tail, _)| tail != id);
        self.notes.push(Entry {
            id,
            channel,
            key,
            velocity,
            holds,
            released: false,
            deaf: false,
            sounding: true,
            off_velocity: None,
        });
    }

    fn lift(
        &mut self,
        channel: MidiChannel,
        key: NoteNumber,
        velocity: V,
        choose: impl FnOnce(KeysDown<'_, Id, V>) -> Option<Id>,
    ) -> Option<Id> {
        let at = self.notes.iter().position(|entry| {
            entry.channel == channel && entry.key == key && entry.is_down() && !entry.deaf
        })?;
        let ended = self.notes[at];
        let state = self.state(channel);
        if self.is_mono(ended.channel) && state.current == Some(ended.id) {
            // The key that went up is not one to return to.
            self.notes[at].released = true;
            let silent = KeysDown {
                entries: self.notes.iter(),
                channel,
                silent: true,
            };
            let chosen = silent
                .clone()
                .next()
                .and_then(|_| choose(silent.clone()))
                .filter(|&to| silent.clone().any(|key| key.id == to));
            self.notes[at].released = false;
            if let Some(to) = chosen {
                self.give_back(at, to);
                return Some(ended.id);
            }
        }
        let pedal = self.state(channel).damper;
        let entry = &mut self.notes[at];
        entry.off_velocity = Some(velocity);
        if entry.sounding {
            self.out
                .extend(entry.release_when(|holds| holds.key_up(pedal).is_now()));
        } else {
            entry.released = true;
        }
        self.notes.retain(|entry| !entry.is_gone());
        Some(ended.id)
    }

    /// The key of the note at `at` went up and the note `to`, whose key is down, sounds in its
    /// place.
    fn give_back(&mut self, at: usize, to: Id) {
        let from = self.notes[at];
        let state = self.state(from.channel);
        let legato = state.legato || self.config.mono_overlap == Overlap::Legato;
        let glide_from = state.portamento.then_some(from.key);
        self.notes.remove(at);
        let Some(entry) = self.notes.iter_mut().find(|entry| entry.id == to) else {
            return;
        };
        entry.sounding = true;
        entry.holds = Holds::struck();
        if legato && from.sounding && from.holds.is_caught_by_sostenuto() {
            entry.holds.sostenuto_down();
        }
        let note = Note {
            id: to,
            channel: entry.channel,
            key: entry.key,
            data: entry.velocity,
            glide_from: glide_from.filter(|&source| source != entry.key),
            portamento_source: None,
        };
        // A key returned to sounds again, so its earlier sound is the note's.
        self.tails.retain(|&(tail, _)| tail != to);
        if from.sounding {
            self.keep_tail(from.id, from.channel);
        }
        self.out.push(match (from.sounding, legato) {
            (false, _) => Event::Start(note),
            (true, true) => Event::Retarget {
                from: from.id,
                to: note,
            },
            (true, false) => Event::Retrigger {
                from: from.id,
                to: note,
            },
        });
        let state = self.state_mut(note.channel);
        state.current = Some(to);
        state.last_key = Some(note.key);
    }

    /// Keeps the sound of note `id` for All Sound Off until it ends.
    fn keep_tail(&mut self, id: Id, channel: MidiChannel) {
        push_tail(&mut self.tails, &mut self.losses, id, channel);
    }

    /// Makes room: the oldest released note goes, else the oldest note, which is told to stop
    /// and counted.
    fn evict(&mut self) {
        let released = self.notes.iter().position(|entry| entry.released);
        let gone = self.notes.remove(released.unwrap_or(0));
        if released.is_none() {
            if gone.sounding {
                self.out.push(Event::Stop(gone.id));
            }
            self.losses += Losses::evicted(1);
        }
    }

    fn control(&mut self, channel: MidiChannel, controller: ControllerNumber, value: U7) {
        let pedal_or_mode =
            matches!(controller.get(), 64..=69 | 84) || controller.is_channel_mode();
        if pedal_or_mode && self.config.pedals_and_modes == PedalsAndModes::Keep {
            return;
        }
        let omni = self.is_omni_on(channel);
        match controller {
            ControllerNumber::DAMPER_PEDAL => self.set_damper(channel, value.is_on()),
            ControllerNumber::SOSTENUTO => self.set_sostenuto(channel, value.is_on()),
            ControllerNumber::SOFT_PEDAL => self.state_mut(channel).soft = value.is_on(),
            ControllerNumber::HOLD_2 => self.state_mut(channel).hold_2 = value.is_on(),
            ControllerNumber::PORTAMENTO_ON_OFF => {
                self.state_mut(channel).portamento = value.is_on();
            }
            ControllerNumber::LEGATO_FOOTSWITCH => self.state_mut(channel).legato = value.is_on(),
            ControllerNumber::PORTAMENTO_CONTROL => {
                self.state_mut(channel).source = Some(NoteNumber::from(value));
            }
            ControllerNumber::RESET_ALL_CONTROLLERS if !omni => {
                self.set_damper(channel, false);
                self.set_sostenuto(channel, false);
                let state = self.state_mut(channel);
                state.soft = false;
                state.hold_2 = false;
                state.portamento = false;
            }
            ControllerNumber::ALL_NOTES_OFF if !omni => self.all_notes_off(channel),
            ControllerNumber::ALL_SOUND_OFF => self.all_sound_off(channel),
            ControllerNumber::OMNI_MODE_OFF
            | ControllerNumber::OMNI_MODE_ON
            | ControllerNumber::MONO_MODE_ON
            | ControllerNumber::POLY_MODE_ON => self.mode_message(channel, controller, value),
            _ => {}
        }
    }

    /// Takes a mode message, `124` to `127`, read on a Basic Channel.
    fn mode_message(&mut self, channel: MidiChannel, controller: ControllerNumber, value: U7) {
        let mut next = *self.flags(channel);
        let mut value = value;
        if controller == ControllerNumber::MONO_MODE_ON {
            const ONE: U7 = U7::new(1).unwrap();
            match self.config.basic_channels {
                // A channel of its own is all the channels its instrument has.
                BasicChannels::Each { .. } if value > ONE => return,
                BasicChannels::Each { .. } => value = ONE,
                // M is ignored while the Omni flag is on (p. 23).
                BasicChannels::One(_) if self.flags(channel).mode().is_omni_on() => value = ONE,
                BasicChannels::One(_) if NumberOfChannels::from_data_byte(value).is_none() => {
                    return;
                }
                BasicChannels::One(_) => {}
            }
        }
        match self.config.basic_channels {
            // Omni is not available (p. 23).
            BasicChannels::Each { .. } => {
                if !matches!(
                    controller,
                    ControllerNumber::OMNI_MODE_OFF | ControllerNumber::OMNI_MODE_ON
                ) {
                    next.receive(channel, controller, value);
                }
            }
            BasicChannels::One(instrument) => {
                next.receive(channel, controller, value);
                if instrument.mode_4 == Mode4::Ignored && next.mode() == Mode::OmniOffMono {
                    return;
                }
            }
        }
        self.enter(channel, next);
    }

    /// Releases every note of the instrument on the Basic Channel `basic`, and gives it `flags`.
    fn enter(&mut self, basic: MidiChannel, flags: channel_mode::Receiver) {
        // The channels are those of the mode it leaves.
        for channel in MidiChannel::all() {
            if channel == basic || self.is_voice_channel(channel) {
                self.all_notes_off(channel);
            }
        }
        match &mut self.modes {
            Modes::Each(modes) => modes[basic.index()] = flags,
            Modes::One { flags: one, .. } => *one = flags,
        }
    }

    fn basic_channel_of(&self, channel: MidiChannel) -> MidiChannel {
        match self.config.basic_channels {
            BasicChannels::Each { .. } => channel,
            BasicChannels::One(instrument) => instrument.channel,
        }
    }

    fn write_mode_settings(&mut self, channel: MidiChannel, settings: ModeSettings) {
        let ModeSettings { omni, mono, source } = settings;
        let basic = self.basic_channel_of(channel);
        let each = matches!(self.config.basic_channels, BasicChannels::Each { .. });
        let omni = omni && !each;
        let mode = match (omni, mono.is_some()) {
            (true, false) => Mode::OmniOnPoly,
            (true, true) => Mode::OmniOnMono,
            (false, false) => Mode::OmniOffPoly,
            (false, true) => Mode::OmniOffMono,
        };
        let mut next = channel_mode::Receiver::new(basic, mode);
        // A channel of its own has one channel, whatever was asked.
        if let Some(channels) = mono.filter(|_| !each) {
            next.receive(
                basic,
                ControllerNumber::MONO_MODE_ON,
                channels.to_data_byte(),
            );
        }
        let ignored = matches!(
            self.config.basic_channels,
            BasicChannels::One(Instrument {
                mode_4: Mode4::Ignored,
                ..
            })
        ) && mode == Mode::OmniOffMono;
        let now = *self.flags(basic);
        if !ignored
            && (now.mode(), mono.map(|_| now.channels()))
                != (next.mode(), mono.map(|_| next.channels()))
        {
            self.enter(basic, next);
        }
        self.state_mut(channel).source = source;
    }

    fn set_damper(&mut self, channel: MidiChannel, down: bool) {
        self.state_mut(channel).damper = down;
        if down {
            return;
        }
        for entry in &mut self.notes {
            if entry.channel == channel {
                self.out
                    .extend(entry.release_when(|holds| holds.sustain_up().is_now()));
            }
        }
    }

    fn set_sostenuto(&mut self, channel: MidiChannel, down: bool) {
        // The pedal acts on the change, so a value that repeats it latches no later note.
        if !self.config.sostenuto || !self.state_mut(channel).sostenuto.set_down(down) {
            return;
        }
        for entry in &mut self.notes {
            if entry.channel != channel || !entry.sounding || entry.released {
                continue;
            }
            if down {
                entry.holds.sostenuto_down();
            } else {
                self.out
                    .extend(entry.release_when(|holds| holds.sostenuto_up().is_now()));
            }
        }
    }

    fn all_notes_off(&mut self, channel: MidiChannel) {
        let pedal = self.state(channel).damper;
        for entry in &mut self.notes {
            if entry.channel != channel || entry.released {
                continue;
            }
            if entry.sounding {
                self.out
                    .extend(entry.release_when(|holds| holds.key_up(pedal).is_now()));
            } else {
                entry.released = true;
            }
        }
        self.notes.retain(|entry| !entry.is_gone());
    }

    fn all_sound_off(&mut self, channel: MidiChannel) {
        for entry in &self.notes {
            if entry.channel == channel && entry.sounding {
                self.out.push(Event::Stop(entry.id));
            }
        }
        self.notes.retain(|entry| entry.channel != channel);
        for &(id, on) in &self.tails {
            if on == channel {
                self.out.push(Event::Stop(id));
            }
        }
        self.tails.retain(|&(_, on)| on != channel);
    }
}

/// Puts the sound of note `id` in `tails`, once; a full list forgets its oldest and counts it
/// in `losses`.
fn push_tail<Id: Copy + Eq>(
    tails: &mut Vec<(Id, MidiChannel)>,
    losses: &mut Losses,
    id: Id,
    channel: MidiChannel,
) {
    tails.retain(|&(tail, _)| tail != id);
    if tails.len() == tails.capacity() {
        tails.remove(0);
        *losses += Losses::evicted(1);
    }
    tails.push((id, channel));
}

impl<Id: Copy + Eq> Receiver<Id, U7> {
    /// Reads one MIDI 1.0 Channel Voice message of `channel`.
    ///
    /// A Note On is your strike `id`, and `choose` is as in [`note_off`](Self::note_off). A Note On with
    /// velocity 0 is a Note Off (p. 10) with the velocity of a key without velocity sensing, 64. A
    /// message that is neither a note nor a Control Change changes no note.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi1::receiver::{Config, Event, Receiver};
    /// # use tutti_midi1::{MidiChannel, U7};
    /// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(16).unwrap()));
    /// # let channel = MidiChannel::MIN;
    /// # let (c4, e4) = (NoteNumber::new(60).unwrap(), NoteNumber::new(64).unwrap());
    /// # let velocity = U7::new(100).unwrap();
    /// # use tutti_midi1::channel_voice::Message;
    /// receiver.receive(channel, Message::note_on(c4, velocity), 1, |_| None);
    /// let off = receiver.receive(channel, Message::note_on(c4, U7::MIN), 2, |_| None);
    /// assert_eq!(off.note, Some(1));
    /// ```
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        message: channel_voice::Message,
        id: Id,
        choose: impl FnOnce(KeysDown<'_, Id, U7>) -> Option<Id>,
    ) -> Received<'_, Id, U7> {
        const WITHOUT_VELOCITY_SENSING: U7 = U7::new(64).unwrap();
        match message {
            channel_voice::Message::NoteOn { note, velocity } if velocity == U7::MIN => {
                self.note_off(channel, note, WITHOUT_VELOCITY_SENSING, choose)
            }
            channel_voice::Message::NoteOn { note, velocity } => {
                self.note_on(channel, note, velocity, id)
            }
            channel_voice::Message::NoteOff { note, velocity } => {
                self.note_off(channel, note, velocity, choose)
            }
            channel_voice::Message::ControlChange { controller, value } => Received {
                note: None,
                events: self.control_change(channel, controller, value),
            },
            _ => {
                self.out.clear();
                Received {
                    note: None,
                    events: &self.out,
                }
            }
        }
    }
}
