//! Read and write MIDI files: songs saved as timed notes and settings.
//!
//! A MIDI file does not hold sound. It holds what was played: which key, when, how hard, on which
//! instrument. This crate reads such a file into Rust values and writes it back.
//!
//! There are two kinds. A *Standard MIDI File* (`.mid`, SMF 1.0) is the common one. A *Clip File*
//! (`.midi2`, M2-116) is the newer one for MIDI 2.0.
//!
//! It does no file I/O: you give it bytes and get bytes.
//!
//! # Quick start
//!
//! Writing a one-note song to bytes, then reading it back:
//!
//! ```
//! use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
//! use tutti_midi_file::smf::track::Track;
//! use tutti_midi_file::tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
//! use tutti_midi_file::{Smf, Tick};
//!
//! // Middle C (60) for one quarter note, at 480 ticks to the quarter note.
//! let middle_c = NoteNumber::new(60).unwrap();
//! let loud = U7::new(100).unwrap();
//! let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, middle_c, loud);
//!
//! let song = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
//! let bytes = song.to_bytes();
//!
//! let read = Smf::from_bytes(&bytes)?;
//! let note = read.tracks()[0].notes().next().unwrap();
//! assert_eq!((note.note, note.start, note.end), (middle_c, Tick::new(0), Tick::new(480)));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # What should you use?
//!
//! - [`Smf`] is a `.mid` file.
//! - [`Clip`] is a `.midi2` file.
//! - [`MidiFile`] is either, for when you do not know which you have.
//! - [`Tick`] is a time in a file.
//!
//! Inside an [`Smf`]:
//!
//! - [`smf::track::Track`] is one list of timed events, often one instrument.
//! - [`smf::track::Event`] is one of them: a note or other MIDI message, a System Exclusive message
//!   (a manufacturer's own data), or a meta event.
//! - [`smf::meta`] has the meta events: facts about the song, such as tempo and lyrics, that are
//!   not sent to an instrument.
//! - [`smf::Sequence`] puts the tracks that play together on one timeline, in beats or seconds.
//! - [`Smf::to_clip`] converts to a [`Clip`].
//!
//! Inside a [`Clip`]:
//!
//! - [`clip::SequenceData`] is the music.
//! - [`clip::ConfigurationHeader`] is what sets up the instrument first.
//!
//! Each event there is a UMP packet, the message format of MIDI 2.0 (see `tutti_ump`).
//!
//! # Two kinds of file
//!
//! The two hold different things, so they are two types.
//!
//! | | [`Smf`] | [`Clip`] |
//! |---|---|---|
//! | holds | a format, a division, tracks, a copyright notice | ticks per quarter note, a header, one sequence |
//! | an event is | a [`smf::track::Event`] | a UMP packet as it stands in the file |
//! | tempo and meter | Set Tempo and Time Signature meta events | Flex Data messages |
//! | built with | [`Smf::new`] | [`Clip::new`] |
//! | read with | [`Smf::from_bytes`] | [`Clip::from_bytes`] |
//! | converts | [`Smf::to_clip`] | |
//!
//! Positions are whole ticks, so a file that is written and read again keeps every event on its
//! tick.
//!
//! Nothing converts between MIDI 1.0 and MIDI 2.0 data on the way. A MIDI 1.0 Note On with velocity
//! 0 means "key up", and it stays as written.
//!
//! # A Standard MIDI File
//!
//! A file that is read and written again holds the same events, System Exclusive and meta events
//! included. The bytes can differ in how they are packed (running status).
//!
//! ## What opens a track
//!
//! Four items must stand at the very start of a track, so they are fields rather than events
//! ([`meta::Opening`]).
//!
//! A track's name is set with [`Track::named`]. The copyright notice, Sequence Number and SMPTE
//! Offset (a starting clock time) belong to the file. Set them with [`FirstTrack`] or, for format
//! 2, [`Pattern`].
//!
//! ## Files that break the rules
//!
//! Many real files put those items in the wrong place, leave out the tempo, or never finish a
//! System Exclusive message.
//!
//! Reading one does not fail. The read corrects it so it can be written back, and lists each
//! correction in [`Smf::read_changes`].
//!
//! A file you build with [`Smf::new`] is checked instead, and refused with a
//! [`smf::read::BuildError`].
//!
//! ## Tempo and time signature
//!
//! A reader assumes 120 beats per minute in 4/4 for a file that says nothing (SMF 1.0 section 2.2).
//! [`Smf::new`] and a read add those two events where a timeline lacks them.
//!
//! [`smf::Sequence::tempo_map`] turns the tempo events into a map between ticks, beats and seconds.
//! Reading a file changes no tempo in your program: apply the map yourself.
//!
//! A file stores a tempo as whole microseconds per quarter note. So 174 BPM reads back as about
//! 174.0003.
//!
//! ## Frame time
//!
//! Some files count ticks by video frames instead of beats ([`smf::header::Division::Smpte`], 29.97
//! being 30000/1001).
//!
//! Such a file has no beats, tempo map or time signature of its own ([`Time::Smpte`]).
//! [`smf::Sequence::events_in_seconds`] gives its times. To place it on beats, pass your own tempo
//! map to [`timelines`](smf::Sequence::timelines), or the 120 beats per minute that
//! [`tempo_map`](smf::Sequence::tempo_map) answers for it. It cannot become a clip.
//!
//! ## Format 2
//!
//! A format 2 file holds separate pieces, one per track. [`Smf::sequences`] gives each with its own
//! tempo map.
//!
//! A format number above 2 is undefined, so it is read as format 2 (section 2.1) and written back
//! unchanged.
//!
//! ## Cut-off files
//!
//! A file that ends too soon is an error, never a shorter song
//! ([`smf::read::ParseError::ChunkTruncated`] and its siblings).
//!
//! # A Clip File
//!
//! A [`Clip`] keeps its packets as stored. Padding and timing-helper messages (NOOP, JR Clock, JR
//! Timestamp) and undefined Utility messages are not kept as events. Any other packet is kept,
//! known or not.
//!
//! A broken file is reported as the [`clip::ParseError`] for the M2-116 rule, with the word where
//! it was found.
//!
//! The messages before the point named *Start of Clip* are the [`ConfigurationHeader`]. It has a
//! timeline of its own. A tempo or time signature there holds from the first tick of the music.
//!
//! A bar starts at tick 0 of the music. A short opening bar (a pickup) is a bar with its own Set
//! Time Signature, followed by another.
//!
//! # Converting to a Clip File
//!
//! [`Smf::to_clip`] converts a format 0 or 1 file that counts in beats. Meta events become the Flex
//! Data messages that M2-116 Appendix B names.
//!
//! Nothing is lost silently: [`Output::dropped`](smf::to_clip::Output::dropped) lists what has no
//! counterpart. A tempo or time signature that a Clip File cannot place exactly is moved, and
//! listed in [`Output::moved`](smf::to_clip::Output::moved).
//!
//! There is no conversion the other way.
//!
//! # Files on disk
//!
//! Read a file with `std::fs::read` and pass the bytes to `from_bytes`. Write the result of
//! `to_bytes` yourself. To replace a file safely, write a temporary file beside it and rename.
//!
//! # The two kinds cannot be mixed
//!
//! Mixing them is a compile error. A track takes no Clip File header setting:
//!
//! ```compile_fail,E0599
//! use tutti_midi_ci::profile_configuration::id;
//! use tutti_midi_ci::profile_configuration::self as ci_profile;
//! use tutti_midi_ci::profile_configuration::clip_file::SetProfileOn;
//! use tutti_midi_file::smf::track::Track;
//!
//! let on = SetProfileOn { destination: ci_profile::Destination::Group, profile: id::Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap() };
//! let _ = Track::new().set_profile_on(on);
//! ```
//!
//! A clip's sequence has no track name:
//!
//! ```compile_fail,E0599
//! let _ = tutti_midi_file::clip::SequenceData::new().named("Lead");
//! ```
//!
//! A meta event is not a packet, so a clip takes none:
//!
//! ```compile_fail,E0277
//! use tutti_midi_file::Tick;
//! use tutti_midi_file::smf::meta;
//! use tutti_units::Bpm;
//!
//! let _ = tutti_midi_file::clip::SequenceData::new().push(Tick::new(0), meta::Event::tempo(Bpm::new(120.0).unwrap()).unwrap());
//! ```
//!
//! A clip has no `to_clip`, because it already is one:
//!
//! ```compile_fail,E0599
//! use tutti_midi_file::Clip;
//! use tutti_midi_file::clip::ConfigurationHeader;
//! use tutti_ump::utility::TicksPerQuarterNote;
//!
//! let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), tutti_midi_file::clip::SequenceData::new())
//!     .unwrap();
//! let _ = clip.to_clip();
//! ```
//!
//! And it has no `format()`, which only Standard MIDI Files have:
//!
//! ```compile_fail,E0599
//! use tutti_midi_file::Clip;
//! use tutti_midi_file::clip::ConfigurationHeader;
//! use tutti_ump::utility::TicksPerQuarterNote;
//!
//! let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), tutti_midi_file::clip::SequenceData::new())
//!     .unwrap();
//! let _ = clip.format();
//! ```
//!
//! The other crates whose types appear here are re-exported, such as [`tutti_units`], so your
//! `Cargo.toml` does not have to list them.
//!
//! # Crate features
//!
//! None. The crate is `no_std` and needs `alloc`.
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod clip;
pub mod events;
mod limit;
pub mod midi_file;
mod ordered;
pub mod smf;

#[cfg(doc)]
use clip::ConfigurationHeader;
#[cfg(doc)]
use smf::{
    Metrical, Smpte, Time,
    header::{FirstTrack, Format, Pattern},
    meta::{self, Opening},
    read::Change,
    to_clip::{Error, Output},
    track::{self, Track},
};

pub use clip::file::Clip;
pub use midi_file::file::MidiFile;
pub use smf::standard::Smf;
pub use smf::tick::Tick;

/// The MIDI 1.0 numbers and messages a file holds, re-exported.
pub use tutti_midi1;

/// The MIDI-CI messages a file can hold, re-exported.
pub use tutti_midi_ci;

/// The meter maps and SMPTE timecode this crate takes and returns, re-exported.
pub use tutti_music;

/// The tempo map this crate reads out of a file, re-exported.
pub use tutti_tempo;

/// The MIDI 2.0 packets, groups and addresses a clip file holds, re-exported.
pub use tutti_ump;

/// The units this crate's methods take and return, re-exported.
pub use tutti_units;

/// The timecode frames this crate takes and returns, re-exported.
pub use tutti_universal_sysex;

/// Runs the README's example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
