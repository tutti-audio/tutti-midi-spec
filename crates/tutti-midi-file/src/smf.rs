//! [`StandardMidiFile`]: a Standard MIDI File, lossless, with a tempo map.
//!
//! `.mid` is worn by a Standard MIDI File and a MIDI 2.0 Clip File alike, so
//! which decoder runs is decided by the leading bytes ([`MidiFileKind::from_bytes`](crate::MidiFileKind::from_bytes)),
//! never by the name ([`MidiFile::from_bytes`](crate::MidiFile::from_bytes)). A Standard
//! MIDI File is [`Track`]s of `(Tick, SmfEvent)`, the file's division, and the
//! [`TempoMap`](tutti_tempo::TempoMap) its tempo events declare. Ticks are integers, so a file read
//! and written holds the same events with no rounding;
//! [`Sequence::events`] is where they become [`Beat`](tutti_units::Beat)s.
//!
//! The file layer does not translate. An SMF channel message is a MIDI 1.0
//! [`tutti_midi1::channel_voice::ChannelVoice`] on a channel, with no Group, and a MIDI 1.0 Note On at velocity 0 stays
//! one (it is a note-off by the MIDI 1.0 rule, which [`Track::notes`] applies).
//! Translation runs where a clip is loaded for playback. A file allocates and
//! never reaches the audio thread.
//!
//! The bytes are read by a `winnow` parser and written by a fold of pure
//! functions, the reader's inverse (both private). Both parse onto and write
//! from this module's own types ([`SmfEvent`], [`Meta`]).
//!
//! # Everything here is 7-bit
//!
//! An SMF cannot express MIDI 2.0 resolution: a channel message is a
//! [`tutti_midi1::channel_voice::ChannelVoice`] on a channel, with no Group, and the MIDI 2.0 side of the
//! crate (the Clip File) is a *different format*, not a wider encoding of
//! this one.
//!
//! # Truncation
//!
//! A chunk that runs past the end of the file, fewer track chunks than the
//! header declares, or a track that ends mid-event is a
//! [`SmfReadError::Parse`] whose cause is one of the
//! [`SmfParseError`] cut-off variants, with the track
//! and byte offset it was found at. A write the fields cannot hold is
//! [`TracksError::TooLarge`], refused when the
//! file is built.

mod check;
mod defaults;
mod error;
mod event;
mod fault;
mod format;
mod layout;
mod lead;
mod meta;
mod meta_kind;
mod meter;
mod notes;
mod sequence;
mod standard;
mod sysex_run;
mod tick;
mod timebase;
mod timeline;
mod to_clip;
mod track;

pub use error::{SmfReadError, TracksError};
pub use event::{SmfEvent, SysEx};
pub use fault::SmfParseError;
pub use format::{OtherSmfFormat, SmfFormat};
pub use layout::{Layout, LeadTrack, Pattern};
pub use lead::{Lead, LeadRepair, ReadRepair};
pub use meta::{Meta, TextKind};
pub use meta_kind::{
    MalformedMeta, MicrosPerQuarter, OtherMetaKind, SmpteFractionalFrames, SmpteOffset,
};
pub use meter::RefusedTimeSignature;
pub use notes::PairedNote;
pub use sequence::{Clock, Metrical, Sequence, Shared, Smpte};
pub use standard::StandardMidiFile;
pub use tick::Tick;
pub use timebase::Timebase;
pub use timeline::{SmfTimeline, TimelineDrop};
pub use to_clip::{
    Altered, Converted, DropReason, Dropped, LyricChange, Moved, SmfPart, ToClipError,
};
pub use track::Track;

pub(crate) use check::{check_run, check_smf};
pub(crate) use defaults::{specify_tempo_and_meter, tempo_map, tempo_map_of};
pub(crate) use event::channel_packet;
pub(crate) use layout::leads;
pub(crate) use lead::Opening;
pub(crate) use meta_kind::{split_extra, with_extra};
pub(crate) use meter::{Stated, meter_of, stated_of};
pub(crate) use notes::pair_notes;
pub(crate) use sequence::{Timing, Timings};
pub(crate) use sysex_run::{Part, SysexRun, Then};

mod meta_type;
mod read;
mod running;
mod write;

pub(crate) use meta_type::MetaType;
pub(crate) use running::Running;

/// The status byte of a System Exclusive event: `F0` and a length, then the bytes
/// that follow, the last packet of a divided message ending in `F7` (SMF 1.0 section 3.2).
pub(crate) const SYSEX_STATUS: u8 = 0xF0;

/// The status byte of an escape event: `F7` and a length, then the bytes to
/// transmit (SMF 1.0 section 3.2).
pub(crate) const ESCAPE_STATUS: u8 = 0xF7;

/// The status byte of a meta event: `FF`, a type and a length (SMF 1.0 section 3.3).
pub(crate) const META_STATUS: u8 = 0xFF;

/// The widest value a variable-length quantity holds: 28 bits (SMF 1.0 section 1.1).
pub(crate) const VLQ_MAX: u64 = 0x0FFF_FFFF;

pub(crate) use read::read;
pub(crate) use write::{Measured, measure, write};

use tutti_midi_derive::WireEnum;
use tutti_music::SmpteFrameRate;
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_units::Unit;

/// A metrical division in ticks per quarter note, `1..=0x7FFF`: the
/// header's division word has 15 bits for it, and its top bit says SMPTE
/// timing (SMF 1.0 section 2.1). Zero is no division.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "within 1..=32767",
    valid = |raw| raw >= 1 && raw <= 0x7FFF
))]
pub struct SmfTicksPerQuarter(u16);

/// An SMPTE division's resolution within a frame, `1..=255`: the low byte
/// of the division word (SMF 1.0 section 2.1). Zero is no resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "within 1..=255", valid = |raw| raw >= 1))]
pub struct SmfTicksPerFrame(u8);

impl From<SmfTicksPerQuarter> for TicksPerQuarterNote {
    fn from(ticks: SmfTicksPerQuarter) -> Self {
        // `SmfTicksPerQuarter`'s range lies inside `TicksPerQuarterNote`'s (1..=65535).
        TicksPerQuarterNote::new(ticks.get()).unwrap()
    }
}

/// The frame rate an SMPTE division names (SMF 1.0 section 2.1): the high byte
/// of the division word, a negative two's-complement frame count.
///
/// The discriminants are those bytes, [`get`](Self::get) and [`new`](Self::new):
/// -24, -25, -29 and -30 as `0xE8`, `0xE7`, `0xE3` and `0xE2`. The
/// specification says "-29 corresponds to 30 drop frame", the 30000/1001 rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum SmfFrameRate {
    /// -24: 24 frames per second.
    #[wire(0xE8)]
    Fps24,
    /// -25: 25 frames per second.
    #[wire(0xE7)]
    Fps25,
    /// -29: 29.97 frames per second, drop-frame.
    #[wire(0xE3)]
    Fps2997Df,
    /// -30: 30 frames per second, non-drop.
    #[wire(0xE2)]
    Fps30,
}

impl From<SmfFrameRate> for SmpteFrameRate {
    fn from(rate: SmfFrameRate) -> Self {
        match rate {
            SmfFrameRate::Fps24 => Self::Fps24,
            SmfFrameRate::Fps25 => Self::Fps25,
            SmfFrameRate::Fps2997Df => Self::Fps2997Df,
            SmfFrameRate::Fps30 => Self::Fps30,
        }
    }
}

/// The division word of an SMF header (SMF 1.0 section 2.1): what a delta
/// time counts.
///
/// With the word's top bit clear the file is metrical, the word being ticks
/// per quarter note. With it set the file is in SMPTE time: the high byte is
/// the frame rate as a negative two's-complement number and the low byte the
/// ticks per frame, so a tick is a fixed fraction of a second and the file has
/// no beat grid.
///
/// ```
/// use tutti_midi_file::{SmfDivision, SmfFrameRate, SmfTicksPerFrame};
///
/// // The specification's millisecond file: 25 frames a second, 40 ticks a frame.
/// let ms = SmfDivision::Smpte { fps: SmfFrameRate::Fps25, ticks_per_frame: SmfTicksPerFrame::new(40).unwrap() };
/// assert_eq!(ms.word(), 0xE728);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SmfDivision {
    /// Ticks per quarter note.
    Metrical(SmfTicksPerQuarter),
    /// SMPTE time: a frame rate and ticks per frame. The rate is one of the
    /// four the header names ([`SmfFrameRate`]).
    Smpte {
        /// Frames per second.
        fps: SmfFrameRate,
        /// The resolution within a frame.
        ticks_per_frame: SmfTicksPerFrame,
    },
}

impl SmfDivision {
    /// A metrical division of `ticks_per_quarter` for a literal or a constant.
    ///
    /// # Panics
    ///
    /// When `ticks_per_quarter` is not within `1..=32767`.
    #[must_use]
    #[track_caller]
    pub const fn per_quarter(ticks_per_quarter: u16) -> Self {
        Self::Metrical(SmfTicksPerQuarter::new(ticks_per_quarter).unwrap())
    }

    /// The division the header word names.
    ///
    /// # Errors
    ///
    /// [`SmfParseError::ZeroTicksPerBeat`] for the word 0,
    /// [`SmfParseError::InvalidFrameRate`] for a top bit set over a high byte
    /// that is none of -24, -25, -29 and -30, and
    /// [`SmfParseError::ZeroTicksPerFrame`] for an SMPTE division of no
    /// resolution.
    pub(crate) fn from_word(word: u16) -> Result<Self, SmfParseError> {
        let [high, low] = word.to_be_bytes();
        if word & 0x8000 == 0 {
            return SmfTicksPerQuarter::new(word)
                .map(Self::Metrical)
                .ok_or(SmfParseError::ZeroTicksPerBeat);
        }
        let fps = SmfFrameRate::new(high).ok_or(SmfParseError::InvalidFrameRate)?;
        let ticks_per_frame = SmfTicksPerFrame::new(low).ok_or(SmfParseError::ZeroTicksPerFrame)?;
        Ok(Self::Smpte {
            fps,
            ticks_per_frame,
        })
    }

    /// The header word: ticks per quarter note, or the negated frame rate over
    /// the ticks per frame.
    #[must_use]
    pub const fn word(self) -> u16 {
        match self {
            Self::Metrical(ticks) => ticks.get(),
            Self::Smpte {
                fps,
                ticks_per_frame,
            } => u16::from_be_bytes([fps.get(), ticks_per_frame.get()]),
        }
    }
}

/// What an SMF holds, read or authored: the header's format and division and the tracks.
pub(crate) struct SmfParts {
    pub(crate) format: SmfFormat,
    pub(crate) division: SmfDivision,
    pub(crate) tracks: Vec<Track>,
    /// Each track's Sequence Number and SMPTE Offset.
    pub(crate) openings: Vec<Opening>,
    /// The notice of the first track.
    pub(crate) copyright: Option<Box<[u8]>>,
    /// Where the parts came from.
    pub(crate) source: Source,
}

/// Where the parts of a file being built came from.
pub(crate) enum Source {
    /// A caller's [`Layout`]: held to the rules a writer keeps.
    Authored,
    /// A read, with what it changed to make the tracks writable: a read keeps a
    /// file that breaks those rules.
    Read(Vec<ReadRepair>),
}
