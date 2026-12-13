#![doc = include_str!("../README.md")]
//! MIDI **file** codec: the Standard MIDI File (SMF, `.mid`) and the MIDI 2.0
//! Clip File (M2-116, `.midi2`), each its own type, read and written back
//! without losing an event.
//!
//! ## Two kinds of file
//!
//! A [`crate::smf::Smf`] and a [`crate::clip::Clip`] hold different things and can do
//! different things, so they are two types, each with only what is true of it.
//! [`MidiFile`] is the one door that does not know the kind: it reads bytes and
//! answers which kind they were, and the app matches it.
//!
//! | | [`crate::smf::Smf`] | [`crate::clip::Clip`] |
//! |---|---|---|
//! | holds | a format, a division, [`Track`]s, a copyright notice, the repairs a read made | the division (DCTPQ), a [`crate::clip::ConfigurationHeader`], a [`crate::clip::Sequence`] |
//! | an event is | a [`crate::smf::Event`]: a `Midi` message, a `SysEx` (`F0` or `F7`) of any length, a [`Meta`] | a packet, as stored |
//! | tempo and meter | Set Tempo and Time Signature meta events | Flex Data Set Tempo and Set Time Signature messages, in the header or the sequence |
//! | built with | [`crate::smf::Smf::new`] over a [`Format`] | [`crate::clip::Clip::new`] over a header and a sequence |
//! | read with | [`crate::smf::Smf::from_bytes`] ([`crate::smf::ReadError`]) | [`crate::clip::Clip::from_bytes`] ([`crate::clip::ReadError`]) |
//! | converts | [`Smf::to_clip`](crate::smf::Smf::to_clip) gives a [`crate::clip::Clip`] | |
//!
//! Ticks are integers, so a write is exact. [`crate::smf::Smf::sequences`] gives
//! the timelines its tracks share, and a [`crate::smf::Sequence`]'s [`events`](crate::smf::Sequence::events) gives the
//! merged timeline as [`Beat`](tutti_units::Beat)s; [`crate::smf::Sequence::timeline`] and
//! [`crate::clip::Clip::timeline`] give the same as packets for a clip, and
//! [`Track::notes`] and [`crate::clip::Sequence::notes`] pair Note Ons with Note Offs. The
//! file layer does not translate: a MIDI 1.0 Note On at velocity 0 stays one.
//!
//! ## A Standard MIDI File
//!
//! - **A [`crate::smf::Event`]** is a `Midi` message (MIDI 1.0, with no Group), a
//!   `SysEx` of any length (`F0` or `F7`), or a `Meta` (text,
//!   channel prefix, tempo, time and key signature, sequencer-specific, the rest
//!   as bytes). The four metas that open a track (Sequence Number, Track Name,
//!   SMPTE Offset, copyright notice) are the fields of its track ([`Lead`]).
//! - **Lossless in its events.** A read, a write and a read give the same file:
//!   SysEx and meta included, but for what a read repairs (below). Running status
//!   may differ.
//! - **A track's opening metas are fields, a reader repairs.** A [`Track`]
//!   holds its Track Name ([`Track::named`]) and nothing of the file's other
//!   opening metas, so a track cloned out of a file carries none. The Sequence
//!   Number, SMPTE Offset and copyright notice are those of the [`FirstTrack`]
//!   of a format 0 or 1 file or of a format 2 [`Pattern`] and its [`Format`]
//!   ([`crate::smf::Smf::copyright_notice`], [`crate::smf::Smf::sequence_number`],
//!   [`crate::smf::Smf::smpte_offset`]). The writer puts them first at tick 0,
//!   so a late or misplaced one is unwritable; a whole SysEx message is
//!   [`SysEx::Complete`], whose `F7` the writer adds. [`crate::smf::Smf::new`]
//!   refuses what no type prevents ([`crate::smf::BuildError`]): a divided SysEx message
//!   left open or interrupted, a tempo map outside the first track of a
//!   format 1 file.
//!   A read accepts a file that has such an event out of place, makes it
//!   writable (a late or duplicate one dropped, one at tick 0 but not first
//!   moved into the field, a SysEx message closed) and lists each change in
//!   [`crate::smf::Smf::repairs`].
//!   SMF 1.0 section 2.2 asks every file to specify its tempo and time
//!   signature, so a file is never without them: [`crate::smf::Smf::new`] and a
//!   read add a Set Tempo and a Time Signature at tick 0 of the first track of a
//!   format 0 or 1 file (its tracks share one timeline, so one in any track
//!   counts) or of each format 2 pattern, when it has none, the 120 beats a
//!   minute in 4/4 a reader assumes without them. A format above 2 is read as
//!   format 2, each track its own pattern (section 2.1). An SMPTE division gets
//!   them too, where they are inert. A read lists each one it added
//!   ([`ReadRepair::DefaultTempo`], [`ReadRepair::DefaultTimeSignature`]).
//! - **Truncation is an error** ([`crate::smf::ParseError::ChunkCutOff`] and its siblings, with the position it was found at), not a shorter file.
//! - **Format 2** keeps its sequences apart: [`crate::smf::Smf::sequences`] gives
//!   one [`crate::smf::Sequence`] a pattern, each with its own tempo map, and no
//!   timeline merged across tracks, or clip, exists for it. So does a format
//!   above 2, which the specification leaves undefined and a reader may still
//!   read as format 1 or 2 (section 2.1): it is read as format 2, and the word
//!   is kept in [`Format::Format2`] and written back as read.
//! - **Tempo** is [`Metrical::tempo_map`], steps at the tick each Set Tempo
//!   meta event lands on; 120 BPM until the first if none is at the start.
//!   [`Metrical::seconds_at`] integrates it. The map is derived from the
//!   events, so a Set Tempo stays an event of its track and a write gives it back
//!   exactly. It is the file's data and is applied to nothing.
//! - **SMPTE time is read.** A division with its top bit set
//!   ([`crate::smf::Division::Smpte`]) counts ticks of `fps * ticks per frame` a second,
//!   29.97 being 30000/1001: [`Smpte::seconds_at`] and [`crate::smf::Sequence::events_in_seconds`]
//!   answer in seconds. It has no beat grid, tempo map or meter of its own
//!   ([`Clock::Smpte`] holds the rate and ticks per frame only), so
//!   [`timelines`](crate::smf::Sequence::timelines) takes the tempo map that places its seconds
//!   on beats, and it has no clip ([`ToClipError::Smpte`]).
//!
//! ## A Clip File
//!
//! - **Its packets are as stored.** A [`crate::clip::Sequence`] holds `(Tick, Ump)`
//!   pairs. A read leaves out what is no event: its NOOP messages (a write puts
//!   them back where a long gap needs them), JR Clock and JR Timestamp messages,
//!   and the Utility messages M2-104 does not define; a packet no definition
//!   covers is kept as its words, so a read, a write and a read give the same
//!   words.
//! - **Its structure is checked as M2-116 orders it.** The messages before
//!   Start of Clip (Set Profile On, the DCTPQ, configuration messages, at most
//!   one Set Tempo and one Set Time Signature) are the [`crate::clip::ConfigurationHeader`], on a clock
//!   of its own and not on the sequence's timeline; each ordering rule of
//!   sections 3.2 to 7.3 is one [`crate::clip::ParseError`] variant, read with the word it
//!   was found at ([`crate::clip::ReadError::Parse`]). A header Set Tempo is the tempo from
//!   the sequence's first tick, and a header Set Time Signature the meter from
//!   beat 0. The header's leading Set Profile On messages are read typed as
//!   [`SetProfileOn`](tutti_midi_ci::profile::SetProfileOn)s
//!   ([`crate::clip::ConfigurationHeader::profiles`]) and written with [`crate::clip::ConfigurationHeader::profile_on`]; one
//!   that does not read is refused with [`crate::clip::ParseError::ProfileOn`].
//! - **A clip's first bar starts at Start of Clip**, tick 0 of the sequence. A
//!   pickup bar is a first bar with a Set Time Signature of its own length, and
//!   the bar after it starts with a new one; [`Smf::to_clip`](crate::smf::Smf::to_clip) keeps both
//!   on the bar line the pickup's signature makes. The first Set Tempo and Set
//!   Time Signature at tick 0 are written under the Delta Clockstamp before Start
//!   of Clip.
//! - **Tempo and meter** are [`crate::clip::Clip::tempo_map`] and [`crate::clip::Clip::meter_map`],
//!   derived from the Flex Data messages and, like a Standard MIDI File's, the
//!   file's data.
//!
//! ## To a Clip File
//!
//! [`Smf::to_clip`](crate::smf::Smf::to_clip) converts a format 0 or 1 SMF in metrical time: its meta events become
//! the Flex Data messages of M2-116 Appendix B, and what has no UMP form comes
//! back in [`Converted::dropped`], never lost silently. A Set Tempo or Time
//! Signature off the grid a Clip File requires moves to the nearest position and
//! is listed in [`Converted::moved`]. There is no conversion the other way, and a
//! [`crate::clip::Clip`] has none to a clip: it is one already.
//!
//! The crate holds no I/O. A file is read from `&[u8]` ([`MidiFile::from_bytes`],
//! [`crate::smf::Smf::from_bytes`], [`crate::clip::Clip::from_bytes`]) and written as a
//! `Vec<u8>` ([`crate::smf::Smf::to_bytes`], [`crate::clip::Clip::to_bytes`],
//! [`MidiFile::to_bytes`]), as `u32::from_le_bytes` and `to_le_bytes` do. The app
//! reads and writes the bytes: `std::fs`, or an atomic replace through a
//! temporary file beside the target. [`MidiFileKind::from_bytes`] tells the two
//! kinds apart by magic, not by extension. Nothing here touches an OS MIDI API.
//!
//! ## Quick start
//!
//! Build a file, take its bytes, read it back; the tempo map answers in seconds:
//!
//! ```rust
//! use tutti_midi_file::Tick;
//! use tutti_midi_file::smf::{FirstTrack, Format, Meta, Division, Smf, Track};
//! use tutti_units::{Bpm, Seconds};
//! use tutti_midi1::{MidiChannel, U7};
//!use tutti_midi1::channel_voice::NoteNumber;
//!
//! // 120 BPM, then 60 from beat 4, at 480 ticks per quarter.
//! let four_quarters = Tick::new(4 * 480);
//! let track = Track::new()
//!     .meta(Tick::new(0), Meta::tempo(Bpm::new(120.0).unwrap()).unwrap())
//!     .note(Tick::new(0), Tick::new(1_440), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap())
//!     .meta(four_quarters, Meta::tempo(Bpm::new(60.0).unwrap()).unwrap());
//!let file = Smf::new(Division::per_quarter(480), Format::Format0(FirstTrack::new(track)))?;
//!
//! let read = Smf::from_bytes(&file.to_bytes())?;
//! assert_eq!(read, file);
//! let sequence = read.sequences().next().expect("a file has a sequence");
//! assert_eq!(sequence.clock().seconds_at(Tick::new(8 * 480)), Seconds::new(6.0));
//! let notes: Vec<_> = read.tracks()[0].notes().collect();
//! assert_eq!((notes[0].start, notes[0].end), (Tick::new(0), Tick::new(1_440)));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! A clip plays a file's messages as they are: [`crate::smf::Sequence::timeline`] is a [`crate::smf::Timeline`]
//! whose `packets` are `(Beat, Ump)` pairs (channel messages as their packets, SysEx
//! as SysEx7 packets, a divided SysEx as a Start, Continues and an End each at its
//! own event's beat, meta events left out: the tempo is [`Metrical::tempo_map`]) and
//! whose `dropped` lists the SysEx and escape events no packet holds. A format 2
//! file has no one timeline, so [`Smf::to_clip`](crate::smf::Smf::to_clip) refuses it.
//!
//! ### Tempo is the wire's
//!
//! SMF stores tempo as microseconds per quarter note, an integer: `174.0` BPM is
//! not representable and reads back as `174.0002958...`. That is the format.
//!
//! ### The two kinds cannot be mixed
//!
//! What belongs to one kind is not on the other, so a program that puts it there
//! does not compile. A Clip File's configuration header is not a [`Track`]'s:
//!
//! ```compile_fail,E0599
//! use tutti_midi_ci::{ProfileId, profile::{self as ci_profile, SetProfileOn}};
//! use tutti_midi_file::smf::Track;
//!
//! let on = SetProfileOn { target: ci_profile::Target::Group, profile: ProfileId::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap() };
//! let _ = Track::new().profile_on(on);
//! ```
//!
//! A track name is not a [`crate::clip::Sequence`]'s:
//!
//! ```compile_fail,E0599
//!
//!
//! let _ = tutti_midi_file::clip::Sequence::new().named("Lead");
//! ```
//!
//! A meta event is not a packet, so a Clip File's sequence takes no tempo meta
//! event:
//!
//! ```compile_fail,E0277
//! use tutti_midi_file::Tick;
//! use tutti_midi_file::smf::Meta;
//!use tutti_units::Bpm;
//!
//! let _ = tutti_midi_file::clip::Sequence::new().push(Tick::new(0), Meta::tempo(Bpm::new(120.0).unwrap()).unwrap());
//! ```
//!
//! A Clip File is already a clip, so it has no conversion to one:
//!
//! ```compile_fail,E0599
//! use tutti_midi_file::clip::{Clip, ConfigurationHeader};
//! use tutti_ump::utility::TicksPerQuarterNote;
//!
//! let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), tutti_midi_file::clip::Sequence::new())
//!     .unwrap();
//! let _ = clip.to_clip();
//! ```
//!
//! A Clip File has no format word to answer `None` with:
//!
//! ```compile_fail,E0599
//! use tutti_midi_file::clip::{Clip, ConfigurationHeader};
//! use tutti_ump::utility::TicksPerQuarterNote;
//!
//! let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), tutti_midi_file::clip::Sequence::new())
//!     .unwrap();
//! let _ = clip.format();
//! ```
//!
//! ### Reading a file
//!
//! ```rust,no_run
//! use tutti_midi_file::MidiFile;
//!
//! // Which kind? By magic bytes, not by extension: a `.mid` extension on a
//! // Clip File is a real thing that happens.
//! match MidiFile::from_bytes(&std::fs::read("song.mid")?)? {
//!     MidiFile::Smf(file) => {
//!         for track in file.tracks() {
//!             println!("{:?}: {} notes", track.name(), track.notes().len());
//!         }
//!     }
//!     MidiFile::Clip(file) => println!("a clip of {} notes", file.sequence().notes().len()),
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub mod clip;
mod error;
mod kind;
mod midi_file;
mod ordered;
pub mod smf;

#[cfg(doc)]
use smf::{
    Clock, Converted, FirstTrack, Format, Lead, Meta, Metrical, Pattern, ReadRepair, Smpte, SysEx,
    ToClipError, Track,
};

pub use clip::Clip;
pub use error::{ReadError, TooLargeError};
pub use kind::MidiFileKind;
pub use midi_file::MidiFile;
pub use ordered::OutOfOrderError;
pub use smf::Smf;
pub use smf::meter::RefusedTimeSignature;
pub use smf::notes::PairedNote;
pub use smf::tick::Tick;
