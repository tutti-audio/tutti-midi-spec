//! Keeps track of what a MIDI receiver has been told: which notes sound, at what pitch, and
//! where every knob and pedal is.
//!
//! A keyboard sends a message when a key goes down (*Note On*) and another when it comes up (*Note
//! Off*), each with a *velocity*, how hard. Each message names a *channel*, one of 16 parts such as
//! piano or bass, within a *Group*, one of 16 separate streams on one connection. Later messages
//! bend the pitch, press a pedal or move a knob. A [`Receiver`] reads them all and tells you which
//! notes to start, change and stop. It makes no sound.
//!
//! It speaks the MIDI 2.0 Protocol (M2-104 section 7.4), with the MIDI 1.0 rules for notes. MIDI
//! 1.0 messages go through [`translate`](Receiver::translate) first, which feeds a
//! [`Translator`](tutti_ump::translation::Translator). One receiver serves one Group (section
//! 2.1.2), and you give it only that Group's messages.
//!
//! # Quick start
//!
//! Play middle C, then bend it all the way up:
//!
//! ```
//! use core::num::NonZeroUsize;
//! use tutti_midi_receiver::tutti_ump::Group;
//! use tutti_midi_receiver::ChannelSettings;
//! use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
//! use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
//! use tutti_ump::midi2::{BendValue, ChannelVoice, Velocity};
//! use tutti_midi_receiver::{Config, Receiver};
//! use tutti_units::{Cents, Semitones};
//!
//! // Room for 16 notes, the channel settings at the start, and how far one note can bend.
//! let config = Config::new(
//!     midi1::Config::new(NonZeroUsize::new(16).unwrap()),
//!     ChannelSettings::DEFAULT,
//! );
//! let mut receiver = Receiver::<u32>::new(Group::MIN, config);
//! let channel = MidiChannel::MIN;
//! let key = NoteNumber::new(60).unwrap();
//!
//! // Note 60 is middle C. You pick the id, here 1, to know this note by.
//! let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
//! assert_eq!(receiver.receive(channel, on, 1, |_| None), Some(1));
//!
//! // The channel bends by up to 2 semitones, so the note is now 62.
//! let bend = ChannelVoice::PitchBend(BendValue::MAX);
//! receiver.receive(channel, bend, 2, |_| None);
//! assert_eq!(receiver.pitch(1), Some(Semitones::new(62.0)));
//! ```
//!
//! # Which method do you need?
//!
//! **To read messages**, call [`receive`](Receiver::receive) with MIDI 2.0 ones, after
//! [`translate`](Receiver::translate) for MIDI 1.0 ones. Both report [`Event`]s for you to act on.
//!
//! **To ask about a note**, use [`pitch`](Receiver::pitch), or about a channel, use
//! [`channel`](Receiver::channel) and [`channel_notes`](Receiver::channel_notes).
//!
//! **To tell it your sound has stopped**, call [`end`](Receiver::end).
//!
//! **To jump in a recording**, take a [`checkpoint`](Receiver::checkpoint) and
//! [`restore`](Receiver::restore) it.
//!
//! # Ids, threads and time
//!
//! You choose each note's id, unique among the notes the receiver keeps. The receiver owns no
//! voice, starts no thread, takes no time and never waits.
//!
//! # What it keeps
//!
//! Each fact is kept in one of three places, so a message is read once:
//!
//! - [`channel_notes`](Receiver::channel_notes): the keys that are down, the pedals, the
//!   all-off messages, Mono and Poly (one note at a time, or many), Omni (all channels read as
//!   one), the Legato Footswitch, Portamento On/Off and Portamento Control. It stores each
//!   note's [`NoteData`], so a note and its release carry the 16-bit velocity and attribute.
//! - A [`ChannelSettings`] for each channel ([`channel`](Receiver::channel)): the value of
//!   every Control Change, Channel Pressure, Pitch Bend and the Registered Controllers.
//! - A [`PerNoteState`] keyed by the same ids: the per-note controllers, Per-Note Pitch Bend,
//!   Poly Pressure and Per-Note Management.
//!
//! # What a message does
//!
//! - **Note On** starts a note at any velocity. Velocity 0 is a Note On too (section 7.4.2).
//!   **Note Off** releases it with its release velocity (section 7.4.1).
//! - **Control Change** (a knob, slider or pedal) reaches the note rules with its top 7 bits, and
//!   the channel's settings with all 32 (section 7.4.6). The source note of a Portamento Control
//!   (a glide) and the channel count of Mono Mode On are those top 7 bits (section 7.4.6.1).
//!   Control Change 88 is no velocity prefix (section 7.4.6), and 0, 6, 32, 38 and 98 to 101
//!   change nothing.
//! - **Channel Pressure** (pressing harder on keys that are down) and **Pitch Bend** (the pitch
//!   wheel) apply to the whole channel, at 32 bits (sections 7.4.10 and 7.4.11).
//! - **Registered Controllers** (numbered settings) 0 to 5, and Relative ones, set the channel's
//!   settings (sections 7.4.7 and 7.4.8) and stay until set again (MIDI 1.0 Detailed
//!   Specification 4.2.1). RPN 00/03 and 00/04 keep the chosen tuning program and bank. What they
//!   select is the MIDI Tuning Standard's, which is not here. RPN 00/07 is how far one note's
//!   bend reaches (section 7.4.13).
//! - **Assignable Controllers** of bank 120, and Relative ones, are SoundFont's NRPN messages and
//!   are kept as the channel's ([`tutti_ump::soundfont_nrpn`]).
//! - **Other numbers**, registered or assignable, are [`Parameter`]s: each channel keeps the value
//!   of those it has been told ([`parameter`](Receiver::parameter)), in room that
//!   [`Config::parameters`] sets for all 16 channels. A new number is refused, and counted in
//!   [`losses`](Receiver::losses), when the room is full.
//! - **MIDI 1.0 NRPNs** read by [`translate`](Receiver::translate) are off until
//!   [`Config::reads_nrpn`] turns them on, as MIDI 1.0 asks (Non-Registered Parameter Numbers).
//! - **Per-note messages** reach the notes with their number ([`PerNoteState`]):
//!   Poly Pressure (section 7.4.3), the per-note controllers and Per-Note Management (section
//!   7.4.5). A per-note controller number the specification reserves moves no note (section 7.4.4).
//!   The values of all Note Numbers share the room [`Config::per_note_values`] sets
//!   ([`per_note`](Receiver::per_note) reads one); a new one past it is refused and counted.
//! - **Reset All Controllers** (RP-015; Appendix B.2) lifts the pedals, returns the channel's
//!   settings and sets each stored Poly Pressure to 0. It leaves the other per-note values.
//!
//! # Notes that are still fading
//!
//! A *Retarget* or *Retrigger* event moves a sound from one note to another. The note it moved
//! from keeps following its number's per-note values, as a fading tail does, until you call
//! [`end`](Receiver::end) or a Detach arrives (section 7.4.5). Call `end` when nothing of it
//! sounds.
//!
//! # Pitch
//!
//! A sounding note's [`pitch`](Receiver::pitch) is its own pitch plus its channel's
//! ([`channel_pitch`](Receiver::channel_pitch)).
//!
//! The channel's part is the Pitch Bend over its sensitivity, the Channel Tuning, the Master
//! Tuning and the Pitch Control.
//!
//! The note's own part is the first of these that exists, offset by the Per-Note Pitch Bend
//! (section 7.4.15):
//!
//! 1. the Attribute Pitch 7.9 of its Note On;
//! 2. the Pitch 7.25 its number was told;
//! 3. its key, moved by its tuning.
//!
//! An [`Event::PerNote`] says when a note's own pitch moves, and an [`Event::ChannelPitch`] when
//! its channel's does.
//!
//! # Building on it
//!
//! - **Tuning** (the MIDI Tuning Standard, Scale/Octave Tuning):
//!   [`receive_tuned`](Receiver::receive_tuned) takes how far each key sounds from equal
//!   temperament, asked when a note starts, and [`retune`](Receiver::retune) moves a sounding one.
//!   The tuning program and bank are in the channel's [`ChannelSettings`].
//! - **Master Tuning** (CA-025) belongs to a device and arrives in no channel message. Whatever
//!   keeps the Master settings passes it to
//!   [`set_master_tuning`](Receiver::set_master_tuning).
//! - **A channel that ignores a message** (a General MIDI Rhythm Channel): do not pass it here,
//!   and report a Note Off with
//!   [`receive_ignored_note_off`](Receiver::receive_ignored_note_off). For a note that takes no
//!   Note Off, call [`release`](Receiver::release), then [`end`](Receiver::end) when its sound is
//!   over. A System On is [`reset`](Receiver::reset).
//! - **MPE** (MIDI Polyphonic Expression): give each channel of a zone its Manager Channel with
//!   [`set_manager`](Receiver::set_manager), and each note's pitch, pressure and timbre are those
//!   of its two channels. Which channels make a zone is for the layer above.
//!
//! # Memory
//!
//! [`Receiver::new`] sizes it, and nothing allocates after that. It keeps
//! [`Config::channel_notes`]'s count of notes, and follows per-note messages for the notes of
//! twice as many note numbers, for those that sound and those left fading. Each number keeps
//! [`LIVE_NOTES`] notes: an older one stops following its number's controllers. So do the notes
//! of one number when a note starts on one more number than there is room for
//! ([`NoteEvent::Dropped`]): of the numbers whose notes have all been let go, the one whose last
//! start or let-go is longest ago. A note is let go when neither its key nor a pedal keeps it, so
//! no sounding note that either keeps is dropped for a note of another number. [`pitch`](Receiver::pitch) is `None` for a note that stopped
//! following.
//!
//! Besides the notes, the per-note state takes two bytes for each note number and eight for each
//! per-note value there is room for.
//!
//! # Feature flags
//!
//! - `serde`: `Serialize` and `Deserialize` on [`Generator`], [`ParameterCapacity`] and
//!   [`PerNoteCapacity`], which refuse a number outside its range.
//!
//! # Re-exported crates
//!
//! [`midi1`] is `tutti-midi1`, [`tutti_ump`] has the packets and messages, [`tutti_units`] the
//! units, and [`tutti_midi_set`] the sets of channels. Use them through this crate so that the
//! versions always agree.
//!
//! The crate is `no_std` (with `alloc`), does no input or output and has no `unsafe` code.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

// The README's examples compile.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

extern crate alloc;

mod items;
mod parameter;
mod per_note;
mod pool;
mod put_backs;
mod receiver;
mod reset_list;
mod settings;
mod soundfont_selector;
mod system;

pub use items::{ChannelItem, ChannelValue, DataController, Generator, ItemSet};
pub use parameter::{Item, Parameter, ParameterCapacity, ParameterError};
pub use per_note::{
    LIVE_NOTES, MAX_EVENTS as MAX_PER_NOTE_EVENTS, NoteControl, NoteEvent, PerNote,
    PerNoteCapacity, PerNoteState, sensitivity_data,
};
pub use pool::ValuePool;
pub use put_backs::{PutBack, PutBacks};
pub use receiver::{
    CapacityMismatch, Changes, ChannelKind, ChaseCursor, ChaseRecord, Checkpoint, Config, Event,
    LiftedPedals, NoteData, NoteKind, NotePitch, NotePressureParts, NoteStart, ParserState,
    Receiver, ReportAmount, ReportCursor, ReportKinds, ReportRequest, ReportState, RoutedTimbre,
    SystemKind,
};
pub use reset_list::{Reset, ResetList, ResetLists, ResetSetting, ResetValues, Unlisted};
pub use settings::{Changed, Channel, ChannelSettings, Program};
pub use system::{System, TimeCode};

pub use tutti_midi_set;
pub use tutti_midi1 as midi1;
pub use tutti_ump;
pub use tutti_units;
