#![doc = include_str!("../README.md")]
//!
//! # Quick start
//!
//! Read a file, walk its notes, change nothing and write it back. The bytes
//! here are built in memory so the example runs anywhere; a program gets them
//! from `std::fs::read` and stores the result with `std::fs::write`.
//!
//! ```rust
//! use tutti_midi_file::{MidiFile, Tick};
//! use tutti_midi_file::Smf;
//! use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
//! use tutti_midi_file::smf::track::Track;
//! use tutti_midi1::{MidiChannel, U7};
//! use tutti_midi1::channel_voice::NoteNumber;
//!
//! // A one-track file with a middle C that lasts three quarter notes.
//! let track = Track::new().note(
//!     Tick::new(0),
//!     Tick::new(1_440),
//!     MidiChannel::MIN,
//!     NoteNumber::new(60).unwrap(),
//!     U7::new(100).unwrap(),
//! );
//! let original = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
//! let bytes = original.to_bytes();
//!
//! // Read it. `MidiFile` looks at the first bytes to tell the two kinds apart.
//! let MidiFile::Smf(file) = MidiFile::from_bytes(&bytes)? else {
//!     panic!("these bytes are a Standard MIDI File");
//! };
//!
//! // Walk the notes of every track.
//! let mut count = 0;
//! for track in file.tracks() {
//!     for note in track.notes() {
//!         assert_eq!((note.start, note.end), (Tick::new(0), Tick::new(1_440)));
//!         count += 1;
//!     }
//! }
//! assert_eq!(count, 1);
//!
//! // Write it back: the file read again is equal to the one written.
//! assert_eq!(Smf::from_bytes(&file.to_bytes())?, file);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Two kinds of file
//!
//! A [`Smf`] and a [`Clip`] hold different things, so they are two types,
//! each with only the methods that are true of it. Use [`MidiFile`] when you
//! do not know which kind you have: [`MidiFile::from_bytes`] looks at the
//! first bytes (not the file extension) and returns either an [`Smf`] or a
//! [`Clip`], and you match on the result.
//!
//! | | [`Smf`] | [`Clip`] |
//! |---|---|---|
//! | holds | a format, a division, [`Track`]s, a copyright notice, the corrections a read made | the number of ticks per quarter note (the DCTPQ), a [`ConfigurationHeader`], a [`clip::SequenceData`] |
//! | an event is | a [`smf::track::Event`]: a `Midi` message, a `sysex::Event` (`F0` or `F7`) of any length, or a [`meta::Event`] | a UMP packet exactly as it appears in the file |
//! | tempo and meter | Set Tempo and Time Signature meta events | Flex Data Set Tempo and Set Time Signature messages, in the header or the sequence |
//! | built with | [`Smf::new`] over a [`Format`] | [`Clip::new`] over a header and a sequence |
//! | read with | [`Smf::from_bytes`] ([`smf::read::ReadError`]) | [`Clip::from_bytes`] ([`clip::ReadError`]) |
//! | converts | [`Smf::to_clip`] gives a [`Clip`] | |
//!
//! Positions are whole ticks, so a file that is written and read again keeps
//! every event on its tick. This crate does not convert between MIDI 1.0 and
//! MIDI 2.0 data: a MIDI 1.0 Note On with velocity 0 stays a Note On with
//! velocity 0 and is not turned into a Note Off. [`Smf::sequences`] gives the
//! timelines the tracks of an [`Smf`] share, and a [`smf::Sequence`]'s
//! [`events`](smf::Sequence::events) gives the merged timeline as
//! [`Beat`](tutti_units::Beat)s. [`Track::notes`] and
//! [`clip::SequenceData::notes`] pair each Note On with its Note Off.
//!
//! # A Standard MIDI File
//!
//! ## Events
//!
//! A track holds [`smf::track::Event`]s: MIDI 1.0 channel messages, System Exclusive
//! messages of any length (`F0` or `F7`), and meta events such as tempo and
//! text. A file that is read and written again holds the same events, System
//! Exclusive and meta events included. The bytes can differ in running
//! status.
//!
//! ## Metadata at the start of a track
//!
//! A track's name, and a file's copyright notice, Sequence Number and SMPTE
//! Offset, are fields rather than events, because the format requires them at
//! the very start of the track. Set the name with [`Track::named`]. The other
//! three belong to the file: set them with [`FirstTrack`] (format 0 and 1) or
//! [`Pattern`] (format 2) and read them with [`Smf::copyright_notice`],
//! [`Smf::sequence_number`] and [`Smf::smpte_offset`]. The four are called
//! [`meta::Opening`]s. A [`Track`] cloned out of a file carries only its name.
//!
//! ## Files that break the rules
//!
//! Many files in the wild put that metadata in the wrong place, leave out the
//! tempo, or leave a System Exclusive message unfinished. Reading one does not
//! fail. The read corrects the problem so the file can be written back, and
//! records each correction in [`Smf::read_changes`] as a [`smf::read::Change`]: a late or
//! duplicate event is dropped, one at tick 0 but not first is moved into its
//! field, and an unfinished System Exclusive message is closed. A file you
//! build with [`Smf::new`] is checked instead, and refused with a
//! [`smf::read::BuildError`] if it cannot be written.
//!
//! ## Default tempo and time signature
//!
//! SMF 1.0 section 2.2 asks every file to state its tempo and time signature,
//! and says a reader assumes 120 beats per minute in 4/4 without them. When
//! the first track of a format 0 or 1 file (its tracks share one timeline), or
//! a format 2 pattern, has no Set Tempo or Time Signature, [`Smf::new`] and a
//! read add the default at tick 0. A read lists each one it added
//! ([`smf::read::Change::DefaultTempo`], [`smf::read::Change::DefaultTimeSignature`]).
//!
//! ## Truncated files
//!
//! A file cut off before its end is an error ([`smf::read::ParseError::ChunkTruncated`]
//! and its siblings, with the position it was found at), never a shorter file.
//!
//! ## Format 2
//!
//! Format 2 keeps its sequences apart: [`Smf::sequences`] gives one
//! [`smf::Sequence`] per pattern, each with its own tempo map, and there is no
//! timeline merged across tracks and no clip. A format number above 2, which
//! the specification leaves undefined, is read as format 2 with each track its
//! own pattern (section 2.1). The number is kept in [`Format::Format2`] and
//! written back as read.
//!
//! ## Tempo
//!
//! The tempo is the list of Set Tempo events. [`Metrical::tempo_map`] turns it
//! into a map from ticks to beats and seconds (120 BPM until the first Set
//! Tempo if there is none at the start), and [`Metrical::seconds_at`] uses it.
//! The map is derived from the events, so a Set Tempo stays an event of its
//! track and is written back exactly. Reading a file changes no tempo or meter
//! in your program: apply the map yourself.
//!
//! A Standard MIDI File stores tempo as a whole number of microseconds per
//! quarter note, so 174.0 BPM cannot be stored exactly and reads back as about
//! 174.0003 BPM.
//!
//! ## SMPTE time
//!
//! A division with its top bit set ([`smf::header::Division::Smpte`]) counts ticks of
//! `frames_per_second * ticks per frame` a second, with 29.97 being 30000/1001.
//! [`Smpte::seconds_at`] and [`smf::Sequence::events_in_seconds`] answer in
//! seconds. Such a file has no beat grid, tempo map or meter of its own
//! ([`Time::Smpte`] holds the rate and ticks per frame only), so
//! [`timelines`](smf::Sequence::timelines) takes the tempo map that places its
//! seconds on beats. It cannot be converted to a clip ([`smf::to_clip::Error::Smpte`]).
//!
//! # A Clip File
//!
//! A [`Clip`] keeps UMP packets as stored. A [`clip::SequenceData`] holds
//! `(Tick, Ump)` pairs. Padding (NOOP) messages, JR Clock and JR Timestamp
//! messages and the Utility messages that M2-104 does not define are not kept
//! as events (a write puts the padding back where a long gap needs it). Any
//! other packet, even one the specification does not define, is kept as its
//! 32-bit words, so a file that is read and written again keeps the same
//! words.
//!
//! The file's structure is checked against M2-116, and a violation is
//! reported as the matching [`clip::ParseError`] variant (one per ordering
//! rule of sections 3.2 to 7.3), with the position of the word where it was
//! found ([`clip::ReadError::Parse`]).
//!
//! The messages before Start of Clip (Set Profile On, the DCTPQ,
//! configuration messages, at most one Set Tempo and one Set Time Signature)
//! are the [`ConfigurationHeader`]. It has a clock of its own, not the
//! sequence's. A header Set Tempo is the tempo from the sequence's first tick
//! and a header Set Time Signature is the meter from beat 0. The header's
//! leading Set Profile On messages are read as typed
//! [`SetProfileOn`](tutti_midi_ci::profile_configuration::clip_file::SetProfileOn) values
//! ([`ConfigurationHeader::profiles`]) and written with
//! [`ConfigurationHeader::set_profile_on`]. One that cannot be read is refused
//! with [`clip::ParseError::SetProfileOn`].
//!
//! A clip's first bar starts at Start of Clip, tick 0 of the sequence. A
//! pickup bar is a first bar with a Set Time Signature of its own length, and
//! the bar after it starts with a new one; [`Smf::to_clip`] keeps both on the
//! bar line the pickup's signature makes. The first Set Tempo and Set Time
//! Signature at tick 0 are written under the Delta Clockstamp before Start of
//! Clip. [`Clip::tempo_map`] and [`Clip::meter_map`] are derived from the Flex
//! Data messages.
//!
//! # To a Clip File
//!
//! [`Smf::to_clip`] converts a format 0 or 1 SMF in metrical time to a Clip
//! File. Meta events become the Flex Data messages that M2-116 Appendix B
//! assigns to them. Whatever cannot be represented is returned in
//! [`smf::to_clip::Output::dropped`], so nothing is discarded unreported. A tempo or time
//! signature off the grid a Clip File requires moves to the nearest position
//! and is listed in [`smf::to_clip::Output::moved`]. There is no conversion the other
//! way, and a [`Clip`] has no `to_clip` because it already is one.
//!
//! # No file I/O
//!
//! This crate does no file I/O. Read the file into a `Vec<u8>` and pass it to
//! `from_bytes` ([`MidiFile::from_bytes`], [`Smf::from_bytes`],
//! [`Clip::from_bytes`]). Write the result of `to_bytes` yourself
//! ([`MidiFile::to_bytes`], [`Smf::to_bytes`], [`Clip::to_bytes`]), for
//! example with `std::fs::write`. To replace a file safely, write to a
//! temporary file beside it and rename. [`midi_file::Kind::from_bytes`] tells the
//! two kinds apart by their first bytes, not by extension. Nothing here
//! touches an OS MIDI API.
//!
//! # The two kinds cannot be mixed
//!
//! The two file types have different methods, so mixing them is a compile
//! error rather than a runtime failure.
//!
//! A [`Track`] has no `set_profile_on`: that is a Clip File header setting.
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
//! A [`clip::SequenceData`] has no track name:
//!
//! ```compile_fail,E0599
//! let _ = tutti_midi_file::clip::SequenceData::new().named("Lead");
//! ```
//!
//! A meta event is not a packet, so a Clip File's sequence takes no tempo meta
//! event:
//!
//! ```compile_fail,E0277
//! use tutti_midi_file::Tick;
//! use tutti_midi_file::smf::meta;
//! use tutti_units::Bpm;
//!
//! let _ = tutti_midi_file::clip::SequenceData::new().push(Tick::new(0), meta::Event::tempo(Bpm::new(120.0).unwrap()).unwrap());
//! ```
//!
//! A [`Clip`] has no `to_clip`: it already is a clip.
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
//! A [`Clip`] has no `format()`: format numbers belong to Standard MIDI Files.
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
