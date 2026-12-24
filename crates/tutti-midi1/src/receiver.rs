//! A receiver of the MIDI 1.0 channel notes: which notes sound, and how each moves (MIDI 1.0
//! Detailed Specification 4.2.1, with RP-015).
//!
//! [`Receiver`] is the sixteen Channels of one MIDI stream. It reads Note On, Note Off and
//! Control Change ([`note_on`](Receiver::note_on), [`note_off`](Receiver::note_off),
//! [`control_change`](Receiver::control_change), or a whole MIDI 1.0 message with
//! [`receive`](Receiver::receive)) and answers [`Event`]s. It owns no voice, takes no time and
//! never waits. A note is known by the caller's id, which is unique among the notes the
//! receiver keeps; voices, layers, stealing and which keys cut each other are the caller's.
//!
//! # What it keeps
//!
//! - The keys that are down on each Channel, in the order they were struck. A Note Off ends one
//!   strike, the oldest (p. A-4: a transmitter sends one for each Note On). A Note On with
//!   velocity 0 is a Note Off (p. 10).
//! - What keeps a note sounding after its Note Off, as [`holds::Holds`](crate::holds::Holds):
//!   the damper pedal (CC 64, p. A-5) and Sostenuto (CC 66).
//! - All Notes Off (CC 123) releases, so the damper still keeps a note; All Sound Off (CC 120)
//!   stops at once (p. 25; [`Stop`](crate::control_change::Stop)).
//! - The sounds that no note rule reaches and that may still be heard: a note the caller
//!   [fades](Receiver::fade) and the `from` of a [`Event::Retarget`] or [`Event::Retrigger`],
//!   each until [`end`](Receiver::end). All Sound Off, which silences every note sounding on
//!   its Channel (p. 25), stops them too.
//! - The Omni and Poly or Mono flags, as [`channel_mode::Receiver`] (pp. 20 to 24). Each mode
//!   message also does All Notes Off (p. 20).
//! - Legato Footswitch (CC 68, p. 14), Portamento On/Off (CC 65) and Portamento Control
//!   (CC 84, p. 16).
//! - Reset All Controllers (CC 121, RP-015): the damper, Sostenuto, Soft, Hold 2 and
//!   Portamento On/Off return to off. The keys that are down stay down. The Legato Footswitch and a
//!   pending Portamento Control, which RP-015 names in no line, stay as they are.
//!
//! Hold 2 (CC 69) and the Soft pedal (CC 67) are kept as positions
//! ([`is_hold_2_down`](Receiver::is_hold_2_down), [`is_soft_down`](Receiver::is_soft_down)) and
//! change no note: what they do to a sound is the instrument's (p. A-5). The Soft pedal is read
//! as on from 64 (General MIDI 2 section 3.3.10), and starts off.
//!
//! # Mono
//!
//! A Mono Channel (Mode 2 or 4, or any Channel while the Legato Footswitch is down) sounds one
//! note. A Note On takes the sound over from the note the Channel had:
//! [`Event::Retarget`] without a new attack when a key was still down (p. 22: "change pitch to
//! the new note, but not restart the envelopes"), else [`Event::Retrigger`].
//! [`Overlap::Retrigger`] makes an overlapped note attack anew, but not while the footswitch
//! is down. A key still down under the sounding one stays in the Channel's keys. When the
//! sounding note's key goes up and others are down, the specification leaves open what sounds
//! next: [`note_off`](Receiver::note_off) asks its caller.
//!
//! A Mono Mode On with M other than 1 is ignored while Omni is off (p. 23 lets a receiver
//! ignore a mode it lacks), its All Notes Off with it; while Omni is on, M is ignored (p. 23).
//!
//! # Omni
//!
//! With [`BasicChannels::Each`], the default, every Channel is its own Basic Channel and Omni
//! is not available: an Omni message does All Notes Off and leaves the mode (p. 23).
//! [`BasicChannels::One`] is one instrument on one Basic Channel with all four modes. While
//! Omni is on it reads the voice messages of every Channel as its Basic Channel's (p. 21), and
//! ignores All Notes Off (p. 24) and Reset All Controllers (p. 25). Events name the Basic
//! Channel.
//!
//! # Velocity
//!
//! The velocity type `V` is the caller's and is only carried: [`U7`] for MIDI 1.0, a wider one
//! for a MIDI 2.0 caller, for whom a Note On of any velocity starts a note.
//!
//! # Building on it
//!
//! Pitch, pressure, per-note controllers, tuning, General MIDI and MPE are other layers'. They
//! know each note by the caller's id and use:
//!
//! - **MIDI 2.0:** the velocity type `V`. [`Received::note`] is the strike a Note Off ended,
//!   for per-note state keyed by the same id, and [`keys_down`](Receiver::keys_down), read
//!   before an All Notes Off, lists the keys it will lift.
//! - **Tuning:** [`sounding_notes`](Receiver::sounding_notes) lists the notes a change may
//!   retune; [`Event::Retarget`] and [`Event::Retrigger`] say when a sound changes key.
//! - **A Channel that ignores a message** (a General MIDI Rhythm Channel): its layer does not
//!   pass the message here. For a note that takes no Note Off, it calls
//!   [`release`](Receiver::release) and [`end`](Receiver::end) when its sound is over.
//! - **MPE:** [`note_on`](Receiver::note_on), [`note_off`](Receiver::note_off) and
//!   [`control_change`](Receiver::control_change) keep the notes of a Zone, a Zone-wide pedal
//!   passed once for each Channel.
//!
//! # Capacity
//!
//! [`Receiver::new`] sizes it, and nothing allocates after that. A note started when it is full
//! takes the place of the oldest released note, else of the oldest note, which is then told to
//! stop if it sounds and counted in [`losses`](Receiver::losses).
//!
//! It also keeps up to as many faded and taken-over sounds. The caller must call
//! [`end`](Receiver::end) when such a sound ends: the `id` it [faded](Receiver::fade) and the
//! `from` of a [`Event::Retarget`] or [`Event::Retrigger`]. Past that many the oldest is
//! forgotten, All Sound Off no longer names it, and it is counted in
//! [`losses`](Receiver::losses).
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
//! receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MAX);
//! receiver.note_on(channel, key, velocity, 1);
//! // The damper keeps the note: the Note Off releases nothing yet.
//! let ended = receiver.note_off(channel, key, velocity, |mut keys| {
//!     keys.next_back().map(|key| key.id)
//! });
//! assert_eq!(ended.note, Some(1));
//! assert_eq!(ended.events, []);
//! let events = receiver.control_change(channel, ControllerNumber::DAMPER_PEDAL, U7::MIN);
//! assert_eq!(events, [Event::Release { id: 1, velocity: Some(velocity) }]);
//! receiver.end(1);
//! ```

use alloc::vec::Vec;
use core::convert::Infallible;
use core::num::NonZeroUsize;

use tutti_units::Losses;

use crate::channel_mode::{self, Mode};
use crate::channel_voice::{self, NoteNumber};
use crate::control_change::ControllerNumber;
use crate::holds::{Holds, SostenutoPedal};
use crate::{MidiChannel, U7};

/// Which Channels are Basic Channels (pp. 20 and 21).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BasicChannels {
    /// Every Channel is its own, in Mode 3, or in Mode 4 when `mono`. Omni is not available.
    Each {
        /// Whether each Channel starts in Mono.
        mono: bool,
    },
    /// One instrument with one Basic Channel, which starts in `mode`.
    One {
        /// The Basic Channel.
        channel: MidiChannel,
        /// Its mode at the start (p. 21 recommends Omni On).
        mode: Mode,
    },
}

/// What a Mono Channel does with a Note On that comes while a key is down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Overlap {
    /// Moves the sound to the new note without a new attack (p. 22).
    #[default]
    Legato,
    /// Attacks anew, for an instrument that chooses to. The Legato Footswitch is legato all
    /// the same.
    Retrigger,
}

/// What a [`Receiver`] is built with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Config {
    /// The most notes it keeps: those whose key is down and those that sound.
    pub notes: NonZeroUsize,
    /// Its Basic Channels.
    pub basic_channels: BasicChannels,
    /// What a Mono Channel does with an overlapped note.
    pub mono_overlap: Overlap,
    /// Whether CC 66 keeps notes.
    pub sostenuto: bool,
}

impl Config {
    /// Room for `notes` notes, every Channel in Mode 3, legato on overlap, and Sostenuto.
    #[must_use]
    pub const fn new(notes: NonZeroUsize) -> Self {
        Self {
            notes,
            basic_channels: BasicChannels::Each { mono: false },
            mono_overlap: Overlap::Legato,
            sostenuto: true,
        }
    }

    /// This configuration with `basic_channels`.
    #[must_use]
    pub const fn with_basic_channels(mut self, basic_channels: BasicChannels) -> Self {
        self.basic_channels = basic_channels;
        self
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

    /// The most events one call of a [`Receiver`] built with this reports: two for every note,
    /// an All Sound Off that stops every note and every faded or taken-over sound, or a start
    /// and an eviction. A caller that copies the events out can size its buffer with it.
    #[must_use]
    pub const fn max_events(&self) -> usize {
        2 * self.notes.get() + 2
    }
}

/// A note that is given a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Note<Id, V = U7> {
    /// The caller's id of the strike.
    pub id: Id,
    /// Its Channel: the Basic Channel when Omni is on.
    pub channel: MidiChannel,
    /// Its key.
    pub key: NoteNumber,
    /// The velocity it was struck with.
    pub velocity: V,
    /// The source note its pitch glides from: the Portamento Control's, or with Portamento On
    /// the key the sound leaves (p. 16). The rate is the instrument's.
    pub glide_from: Option<NoteNumber>,
}

/// What the caller is to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event<Id, V = U7> {
    /// Sound a new note.
    Start(Note<Id, V>),
    /// Move the sound of `from` to the note `to` without a new attack: legato (pp. 14 and 22),
    /// or a Portamento Control's source note (p. 16). `from` takes no note rule after it, and
    /// All Sound Off stops what it sounded until the caller calls [`end`](Receiver::end), which
    /// it must once nothing of `from` sounds. Several events may name one `to`.
    Retarget {
        /// The note that had the sound.
        from: Id,
        /// The note that has it now.
        to: Note<Id, V>,
    },
    /// The note `to` takes over from `from` with a new attack: a Mono Channel's next note.
    /// `from` takes no note rule after it; what it sounded may still be fading, and All Sound
    /// Off stops it until the caller calls [`end`](Receiver::end), which it must once nothing
    /// of `from` sounds.
    Retrigger {
        /// The note that had the sound.
        from: Id,
        /// The note that has it now.
        to: Note<Id, V>,
    },
    /// Release the note.
    Release {
        /// The note.
        id: Id,
        /// The release velocity of its Note Off, or `None` when it had none (All Notes Off).
        velocity: Option<V>,
    },
    /// Silence the note at once (All Sound Off, or a full receiver). The receiver has
    /// forgotten it.
    Stop(Id),
    /// The damper caught the releasing note ([`Receiver::recapture`]): it returns to its
    /// sustain.
    Recapture(Id),
}

/// What a Note On or Note Off did.
#[derive(Debug, PartialEq)]
pub struct Received<'a, Id, V = U7> {
    /// The strike a Note On started or a Note Off ended, or `None` when the message was for no
    /// note: a Channel the receiver does not read, or a key that is not down.
    pub note: Option<Id>,
    /// What to do, in order.
    pub events: &'a [Event<Id, V>],
}

/// A key that is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyDown<Id, V = U7> {
    /// The caller's id of the strike.
    pub id: Id,
    /// Its key.
    pub key: NoteNumber,
    /// The velocity it was struck with.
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
            velocity: self.off_velocity,
        })
    }
}

/// The keys that are down on a Channel, in the order they were struck.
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
    mode: channel_mode::Receiver,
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
    fn new(channel: MidiChannel, basic_channels: BasicChannels) -> Self {
        let mode = match basic_channels {
            BasicChannels::Each { mono: false } => {
                channel_mode::Receiver::new(channel, Mode::OmniOffPoly)
            }
            BasicChannels::Each { mono: true } => {
                channel_mode::Receiver::new(channel, Mode::OmniOffMono)
            }
            BasicChannels::One { mode, .. } => channel_mode::Receiver::new(channel, mode),
        };
        Self {
            mode,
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
            mode,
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
            mode,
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

    fn is_mono(&self) -> bool {
        self.legato || matches!(self.mode.mode(), Mode::OmniOnMono | Mode::OmniOffMono)
    }
}

/// What a [`Receiver`] has been told that outlives its notes, as
/// [`checkpoint`](Receiver::checkpoint) takes it: each Channel's mode, pedals and switches, its
/// waiting Portamento Control and the key last given the sound. Its size is fixed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Checkpoint {
    channels: [Channel<Infallible>; 16],
}

/// The receiver of one MIDI stream's channel notes, over the caller's note id `Id` and
/// velocity type `V`. See the module docs.
#[derive(Debug)]
pub struct Receiver<Id, V = U7> {
    config: Config,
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
    /// A copy with the original's room: a derived clone would shrink it, and a message would
    /// then allocate.
    fn clone(&self) -> Self {
        let mut notes = Vec::with_capacity(self.config.notes.get());
        notes.extend_from_slice(&self.notes);
        let mut tails = Vec::with_capacity(self.config.notes.get());
        tails.extend_from_slice(&self.tails);
        Self {
            config: self.config,
            channels: self.channels,
            notes,
            tails,
            losses: self.losses,
            out: Vec::with_capacity(self.config.max_events()),
        }
    }
}

impl<Id: Copy + Eq, V: Copy> Receiver<Id, V> {
    /// A receiver built with `config`. Allocates; nothing else does.
    #[must_use]
    pub fn new(config: Config) -> Self {
        let mut channels = [Channel::new(MidiChannel::MIN, config.basic_channels); 16];
        for (state, channel) in channels.iter_mut().zip(MidiChannel::all()) {
            *state = Channel::new(channel, config.basic_channels);
        }
        Self {
            config,
            channels,
            notes: Vec::with_capacity(config.notes.get()),
            tails: Vec::with_capacity(config.notes.get()),
            losses: Losses::ZERO,
            out: Vec::with_capacity(config.max_events()),
        }
    }

    /// Returns what it was built with.
    #[must_use]
    pub fn config(&self) -> Config {
        self.config
    }

    /// Reads a Note On of `key` on `channel`, as the strike `id`. Any velocity starts a note:
    /// a MIDI 1.0 Note On at velocity 0 is a Note Off, which [`receive`](Self::receive) reads.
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

    /// Reads a Note Off of `key` on `channel`: it ends the oldest strike of the key that is
    /// down.
    ///
    /// When that strike is the one sounding on a Mono Channel and other keys are down with no
    /// sound, `choose` is asked which of them sounds next; `None` releases the note as usual.
    /// The sound moves to the chosen note as the [`Overlap`] says. Which key returns is not
    /// the specification's: a last-note instrument takes `keys.next_back()`.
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

    /// Reads a Control Change of `controller` at `value` on `channel`: the pedals, the
    /// switches, Portamento Control, Reset All Controllers and the Channel Mode messages.
    /// Every other controller changes no note.
    pub fn control_change(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: U7,
    ) -> &[Event<Id, V>] {
        self.out.clear();
        // A Channel Mode message is read on the Basic Channel alone, whatever Omni says
        // (p. 20).
        let read = if controller.is_channel_mode() {
            self.is_basic(channel).then_some(channel)
        } else {
            self.voice_channel(channel)
        };
        if let Some(channel) = read {
            self.control(channel, controller, value);
        }
        &self.out
    }

    /// The caller ends note `id` by a rule of its own (a key struck again that replaces it, a
    /// set of keys that cut each other): no pedal keeps it, its key counts as up, and the
    /// damper never takes it again. It still sounds until [`end`](Self::end), so a
    /// Portamento Control may name it.
    pub fn release(&mut self, id: Id) {
        if let Some(entry) = self.notes.iter_mut().find(|entry| entry.id == id) {
            entry.released = true;
        }
        self.notes.retain(|entry| !entry.is_gone());
    }

    /// The sound of note `id` is fading by a rule of the caller's own: the note rules see no
    /// sound of it, as after [`end`](Self::end), so no later note takes it over and no
    /// Portamento Control moves it, but All Sound Off still stops it until
    /// [`end`](Self::end), which the caller must call when the sound ends. A key that is still
    /// down stays down; [`release`](Self::release) it first for no pedal to keep it.
    pub fn fade(&mut self, id: Id) {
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

    /// The sound of note `id` has ended: its voices are gone. A key that is still down stays
    /// down, with no sound.
    pub fn end(&mut self, id: Id) {
        self.tails.retain(|&(tail, _)| tail != id);
        if let Some(entry) = self.notes.iter_mut().find(|entry| entry.id == id) {
            entry.sounding = false;
        }
        self.notes.retain(|entry| !entry.is_gone());
    }

    /// The damper of `channel` takes its releasing notes again, each an [`Event::Recapture`]:
    /// the re-damper of an instrument whose damper, pressed just after the keys are let go,
    /// catches the notes (General MIDI 2 section 3.3.7; MIDI 1.0 has no such rule, so a
    /// Control Change does not do it). Call it after the Control Change that put the damper
    /// down. Nothing while the damper is up, and nothing for a note the caller
    /// [released](Self::release).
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

    /// No Note Off ends note `id` from here on: one for its key ends another strike, or none.
    /// All Notes Off, the pedals and the other all-off messages act on it as before, and once
    /// its sound [ends](Self::end) nothing is left of it. For a layer whose Channel ignores a
    /// Note Off, as a General MIDI Rhythm Channel does.
    pub fn ignore_note_off(&mut self, id: Id) {
        if let Some(entry) = self.notes.iter_mut().find(|entry| entry.id == id) {
            entry.deaf = true;
        }
    }

    /// Puts the Basic Channel of `channel` in Mono or in Poly and leaves Omni as it is, with no
    /// All Notes Off: for a layer that returns a Channel to a status, not for a message, which
    /// is [`control_change`](Self::control_change)'s.
    pub fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        let basic = match self.config.basic_channels {
            BasicChannels::Each { .. } => channel,
            BasicChannels::One { channel: basic, .. } => basic,
        };
        let state = self.state_mut(basic);
        let mode = match (state.mode.mode().is_omni_on(), mono) {
            (true, false) => Mode::OmniOnPoly,
            (true, true) => Mode::OmniOnMono,
            (false, false) => Mode::OmniOffPoly,
            (false, true) => Mode::OmniOffMono,
        };
        state.mode = channel_mode::Receiver::new(basic, mode);
    }

    /// Turns off every voice of `channel`, as MIDI 1.0 asks of a receiver whose Active
    /// Sensing stops (p. 32): the damper and Sostenuto come up, and every note still to be
    /// released is, a note that takes no Note Off too, each an [`Event::Release`] with no
    /// velocity. No key is down afterwards. The voices end as released ones do, and the
    /// modes and switches stay. No mode changes what it does, unlike All Notes Off, which
    /// Omni On ignores.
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
                    velocity: None,
                });
            }
        }
        self.notes.retain(|entry| !entry.is_gone());
        &self.out
    }

    /// Stops every note of `channel`, forgets its keys and returns its pedals, switches, mode
    /// and Portamento Control to what [`new`](Self::new) gave: for a Channel whose use
    /// changes, as an MPE zone taking or leaving it does (M1-100 section 2.2.3), where a
    /// Control Change cannot reach all of them. Each sounding note is an [`Event::Stop`].
    pub fn clear_channel(&mut self, channel: MidiChannel) -> &[Event<Id, V>] {
        self.out.clear();
        self.all_sound_off(channel);
        *self.state_mut(channel) = Channel::new(channel, self.config.basic_channels);
        &self.out
    }

    /// What it has been told that outlives its notes, for [`restore`](Self::restore).
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        let Self {
            config: _,
            channels,
            notes: _,
            tails: _,
            losses: _,
            out: _,
        } = self;
        Checkpoint {
            channels: channels.map(|channel| channel.with_current(None)),
        }
    }

    /// Stops every note, forgets every key and puts each Channel as it was when `checkpoint`
    /// was taken, of a receiver built with the same [`Config`]: for a jump in what is played.
    /// Each sounding note, and each sound still fading, is an [`Event::Stop`].
    /// [`losses`](Self::losses) stay. It does not allocate.
    pub fn restore(&mut self, checkpoint: &Checkpoint) -> &[Event<Id, V>] {
        self.out.clear();
        for channel in MidiChannel::all() {
            self.all_sound_off(channel);
        }
        let Checkpoint { channels } = checkpoint;
        self.channels = channels.map(|channel| channel.with_current(None));
        &self.out
    }

    /// Forgets every note, key and pedal position, and keeps the modes and switches.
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

    /// Returns to the state [`new`](Self::new) gave, keeping [`losses`](Self::losses).
    pub fn reset(&mut self) {
        self.notes.clear();
        self.tails.clear();
        for (state, channel) in self.channels.iter_mut().zip(MidiChannel::all()) {
            *state = Channel::new(channel, self.config.basic_channels);
        }
    }

    /// The keys that are down on `channel`, in the order they were struck.
    #[must_use]
    pub fn keys_down(&self, channel: MidiChannel) -> KeysDown<'_, Id, V> {
        KeysDown {
            entries: self.notes.iter(),
            channel,
            silent: false,
        }
    }

    /// The notes that sound, releasing ones too, oldest first, as `(id, channel, key)`.
    pub fn sounding_notes(&self) -> impl Iterator<Item = (Id, MidiChannel, NoteNumber)> {
        self.notes
            .iter()
            .filter(|entry| entry.sounding)
            .map(|entry| (entry.id, entry.channel, entry.key))
    }

    /// What keeps note `id` open, or `None` for one released or not kept.
    #[must_use]
    pub fn holds(&self, id: Id) -> Option<Holds> {
        self.notes
            .iter()
            .find(|entry| entry.id == id && !entry.released)
            .map(|entry| entry.holds)
    }

    /// The mode the Mode messages left `channel`'s Basic Channel in.
    #[must_use]
    pub fn mode(&self, channel: MidiChannel) -> Mode {
        let basic = match self.config.basic_channels {
            BasicChannels::Each { .. } => channel,
            BasicChannels::One { channel: basic, .. } => basic,
        };
        self.state(basic).mode.mode()
    }

    /// Whether Omni is on for the Basic Channel of `channel`, so that its voice messages are
    /// read from every Channel (p. 21), and All Notes Off and Reset All Controllers are
    /// ignored (pp. 24 and 25). Never with [`BasicChannels::Each`], which has no Omni.
    #[must_use]
    pub fn is_omni_on(&self, channel: MidiChannel) -> bool {
        self.mode(channel).is_omni_on()
            && matches!(self.config.basic_channels, BasicChannels::One { .. })
    }

    /// The Channel a Channel Voice message on `channel` is read as, or `None` when it is not
    /// read: with [`BasicChannels::One`] the Basic Channel while Omni is on or the message is
    /// on it, else `channel` itself. A layer that keeps state for each Channel beside the
    /// receiver keeps it for this one.
    #[must_use]
    pub fn voice_channel(&self, channel: MidiChannel) -> Option<MidiChannel> {
        match self.config.basic_channels {
            BasicChannels::Each { .. } => Some(channel),
            BasicChannels::One { channel: basic, .. } => {
                (self.is_omni_on(basic) || channel == basic).then_some(basic)
            }
        }
    }

    /// The source note of the Portamento Control (CC 84) that waits for the next Note On of
    /// `channel`, or `None` when none does.
    #[must_use]
    pub fn portamento_source(&self, channel: MidiChannel) -> Option<NoteNumber> {
        self.state(channel).source
    }

    /// Whether `channel` sounds one note: its mode is Mono, or the Legato Footswitch is down.
    #[must_use]
    pub fn is_mono(&self, channel: MidiChannel) -> bool {
        self.state(channel).is_mono()
    }

    /// Whether the damper pedal of `channel` is down.
    #[must_use]
    pub fn is_damper_down(&self, channel: MidiChannel) -> bool {
        self.state(channel).damper
    }

    /// Whether the Sostenuto pedal of `channel` is down.
    #[must_use]
    pub fn is_sostenuto_down(&self, channel: MidiChannel) -> bool {
        self.state(channel).sostenuto.is_down()
    }

    /// Whether the Soft pedal (CC 67) of `channel` is down: a new note is then to be played
    /// softer, as the instrument does it (General MIDI 2 section 3.3.10).
    #[must_use]
    pub fn is_soft_down(&self, channel: MidiChannel) -> bool {
        self.state(channel).soft
    }

    /// Whether Hold 2 of `channel` is on.
    #[must_use]
    pub fn is_hold_2_down(&self, channel: MidiChannel) -> bool {
        self.state(channel).hold_2
    }

    /// Whether Portamento is on for `channel`.
    #[must_use]
    pub fn is_portamento_on(&self, channel: MidiChannel) -> bool {
        self.state(channel).portamento
    }

    /// Whether the Legato Footswitch of `channel` is down.
    #[must_use]
    pub fn is_legato_on(&self, channel: MidiChannel) -> bool {
        self.state(channel).legato
    }

    /// What was [evicted](Losses::evicted): a note that was dropped for a new one while its
    /// key was down or it was not yet released, and a faded or taken-over sound, never
    /// [ended](Self::end), that was forgotten for a newer one.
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

    fn is_basic(&self, channel: MidiChannel) -> bool {
        match self.config.basic_channels {
            BasicChannels::Each { .. } => true,
            BasicChannels::One { channel: basic, .. } => channel == basic,
        }
    }

    fn strike(&mut self, channel: MidiChannel, key: NoteNumber, velocity: V, id: Id) {
        let was_down = self.keys_down(channel).next().is_some();
        let state = self.state_mut(channel);
        let source = state.source.take();
        let previous = state.last_key.filter(|_| state.portamento);
        state.last_key = Some(key);
        let portamento = state.portamento;
        let legato = state.legato || self.config.mono_overlap == Overlap::Legato;
        let mono = self.state(channel).is_mono();
        let current = self.state(channel).current;
        self.state_mut(channel).current = Some(id);
        let note = |glide_from: Option<NoteNumber>| Note {
            id,
            channel,
            key,
            velocity,
            glide_from: glide_from.filter(|&from| from != key),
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
        if state.is_mono() && state.current == Some(ended.id) {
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
            velocity: entry.velocity,
            glide_from: glide_from.filter(|&source| source != entry.key),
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
            ControllerNumber::OMNI_MODE_OFF | ControllerNumber::OMNI_MODE_ON => {
                self.all_notes_off(channel);
                if matches!(self.config.basic_channels, BasicChannels::One { .. }) {
                    self.state_mut(channel)
                        .mode
                        .receive(channel, controller, value);
                }
            }
            ControllerNumber::MONO_MODE_ON | ControllerNumber::POLY_MODE_ON => {
                let mut value = value;
                if controller == ControllerNumber::MONO_MODE_ON && value.get() != 1 {
                    if !omni {
                        return;
                    }
                    // M is ignored while Omni is on (p. 23).
                    value = const { U7::new(1).unwrap() };
                }
                self.all_notes_off(channel);
                self.state_mut(channel)
                    .mode
                    .receive(channel, controller, value);
            }
            _ => {}
        }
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
    /// Reads one MIDI 1.0 Channel Voice message of `channel`, a Note On as the strike `id`
    /// and `choose` as in [`note_off`](Self::note_off). A Note On with velocity 0 is a Note
    /// Off (p. 10) with the velocity of a key without velocity sensing, 64. A message that is
    /// neither a note nor a Control Change changes no note.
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
