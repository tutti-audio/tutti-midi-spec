//! Standard MIDI Files (SMF 1.0, `.mid`).
//!
//! A file is a list of [`Track`]s of timed [`Event`]s, a division that says what
//! a tick means, and the tempo map its Set Tempo events describe. Start with
//! [`Smf`]. [`Sequence::events`] converts ticks to [`Beat`](tutti_units::Beat)s.
//!
//! A channel message is a MIDI 1.0
//! [`ChannelVoice`](tutti_midi1::channel_voice::ChannelVoice) message with no
//! Group, and its values are 7-bit. A MIDI 1.0 Note On with velocity 0 stays as
//! it is; it is a Note Off by the MIDI 1.0 rule, which [`Track::notes`] applies.
//! MIDI 2.0 data lives in a [`Clip`](crate::clip::Clip), which is a different
//! format rather than a wider one.
//!
//! # Truncation
//!
//! A cut-off file is an error, never a shorter file: a chunk that runs past the
//! end of the file, fewer track chunks than the header declares, or a track
//! that ends in the middle of an event is a [`ReadError::Parse`] with one of the
//! cut-off [`ParseError`] variants, naming the track and byte offset. A file
//! that is too large to write is refused when it is built
//! ([`BuildError::TooLarge`]).

mod check;
mod defaults;
mod error;
mod event;
mod fault;
mod format;
mod kind;
mod lead;
mod meta;
mod meta_kind;
pub(crate) mod meter;
pub(crate) mod notes;
mod sequence;
mod standard;
mod sysex_run;
pub(crate) mod tick;
mod timeline;
mod to_clip;
mod track;

pub use error::{BuildError, ReadError};
pub use event::{Event, SysEx};
pub use fault::ParseError;
pub use format::{FirstTrack, Format, Pattern};
pub use kind::UndefinedFormat;
pub use lead::{LeadChange, OpeningMeta, ReadChange};
pub use meta::{
    ChannelPrefix, KeySignature, Meta, Other, SequencerSpecific, SetTempo, Text, TextKind,
    TimeSignature,
};
pub use meta_kind::{
    MalformedMeta, MicrosPerQuarter, OtherMetaKind, SmpteFractionalFrames, SmpteOffset,
};
pub use sequence::{Clock, Metrical, Sequence, Smpte};
pub use standard::Smf;
pub use timeline::{Timeline, TimelineDrop};
pub use to_clip::{Altered, Converted, DropReason, Dropped, LyricChange, Moved, Part, ToClipError};
pub use track::Track;

pub(crate) use check::{check_run, check_smf};
pub(crate) use defaults::{specify_tempo_and_meter, tempo_map, tempo_map_of};
pub(crate) use event::channel_packet;
pub(crate) use format::leads;
pub(crate) use kind::Kind;
pub(crate) use lead::Opening;
pub(crate) use meta_kind::{split_extra, with_extra};
pub(crate) use meter::InvalidTimeSignature;
pub(crate) use meter::{Stated, meter_of, stated_of};
pub(crate) use notes::PairedNote;
pub(crate) use notes::pair_notes;
pub(crate) use sysex_run::{RunPart, SysexRun, Then};
pub(crate) use tick::Tick;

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

/// The number of ticks in a quarter note, from 1 to 32767: the resolution of a
/// file whose division is metrical.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "within 1..=32767",
    valid = |raw| raw >= 1 && raw <= 0x7FFF
))]
pub struct TicksPerQuarter(u16);

/// The number of ticks in one SMPTE frame, from 1 to 255: the resolution of a
/// file whose division is SMPTE.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "within 1..=255", valid = |raw| raw >= 1))]
pub struct TicksPerFrame(u8);

impl From<TicksPerQuarter> for TicksPerQuarterNote {
    fn from(ticks: TicksPerQuarter) -> Self {
        // `TicksPerQuarter`'s range lies inside `TicksPerQuarterNote`'s (1..=65535).
        TicksPerQuarterNote::new(ticks.get()).unwrap()
    }
}

/// The frame rate of an SMPTE-timed file: 24, 25, 29.97 (drop-frame) or 30
/// frames per second.
///
/// The file header stores it as a negative number (-24, -25, -29, -30);
/// [`get`](Self::get) and [`new`](Self::new) convert to and from that stored
/// byte (`0xE8`, `0xE7`, `0xE3`, `0xE2`). SMF 1.0 section 2.1 says "-29
/// corresponds to 30 drop frame", the 30000/1001 rate.
///
/// These are the four values the SMF header allows, which is why the type is the header's own
/// and not [`tutti_music::SmpteFrameRate`], the frame rates of SMPTE timecode in general
/// (which `From<FrameRate>` converts to).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum FrameRate {
    /// 24 frames per second (stored as -24).
    #[wire(0xE8)]
    Fps24,
    /// 25 frames per second (stored as -25).
    #[wire(0xE7)]
    Fps25,
    /// 29.97 frames per second, drop-frame, exactly 30000/1001 (stored as -29).
    #[wire(0xE3)]
    Fps2997Df,
    /// 30 frames per second, non-drop (stored as -30).
    #[wire(0xE2)]
    Fps30,
}

impl From<FrameRate> for SmpteFrameRate {
    fn from(rate: FrameRate) -> Self {
        match rate {
            FrameRate::Fps24 => Self::Fps24,
            FrameRate::Fps25 => Self::Fps25,
            FrameRate::Fps2997Df => Self::Fps2997Df,
            FrameRate::Fps30 => Self::Fps30,
        }
    }
}

/// What a tick means in a Standard MIDI File: a fraction of a quarter note
/// ([`Metrical`](Self::Metrical)) or a fraction of a second at an SMPTE frame
/// rate ([`Smpte`](Self::Smpte)).
///
/// A metrical file has beats, a tempo map and a meter. An SMPTE file has none
/// of them, because its ticks are fixed lengths of time. Most files are
/// metrical, with 96 to 960 ticks per quarter note. The header stores the
/// division as one 16-bit word: with the top bit clear it is the ticks per
/// quarter note, and with it set the high byte is the frame rate as a negative
/// number and the low byte the ticks per frame (SMF 1.0 section 2.1).
///
/// ```
/// use tutti_midi_file::smf::{Division, FrameRate, TicksPerFrame};
///
/// // The specification's millisecond file: 25 frames a second, 40 ticks a frame.
/// let ms = Division::Smpte { fps: FrameRate::Fps25, ticks_per_frame: TicksPerFrame::new(40).unwrap() };
/// assert_eq!(ms.word(), 0xE728);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Division {
    /// Ticks per quarter note.
    Metrical(TicksPerQuarter),
    /// SMPTE time: a frame rate and ticks per frame. The rate is one of the
    /// four the header names ([`FrameRate`]).
    Smpte {
        /// Frames per second.
        fps: FrameRate,
        /// The resolution within a frame.
        ticks_per_frame: TicksPerFrame,
    },
}

impl Division {
    /// Creates a metrical division with `ticks_per_quarter` ticks per quarter
    /// note, for literals and constants.
    ///
    /// Use [`TicksPerQuarter::new`] for a value that may be out of range.
    ///
    /// # Panics
    ///
    /// Panics if `ticks_per_quarter` is not from 1 to 32767.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::Division;
    ///
    /// assert_eq!(Division::per_quarter(480).word(), 480);
    /// ```
    #[must_use]
    #[track_caller]
    pub const fn per_quarter(ticks_per_quarter: u16) -> Self {
        Self::Metrical(TicksPerQuarter::new(ticks_per_quarter).unwrap())
    }

    /// The division the header word names.
    ///
    /// # Errors
    ///
    /// [`ParseError::ZeroTicksPerQuarter`] for the word 0,
    /// [`ParseError::InvalidFrameRate`] for a top bit set over a high byte
    /// that is none of -24, -25, -29 and -30, and
    /// [`ParseError::ZeroTicksPerFrame`] for an SMPTE division of no
    /// resolution.
    pub(crate) fn from_word(word: u16) -> Result<Self, ParseError> {
        let [high, low] = word.to_be_bytes();
        if word & 0x8000 == 0 {
            return TicksPerQuarter::new(word)
                .map(Self::Metrical)
                .ok_or(ParseError::ZeroTicksPerQuarter);
        }
        let fps = FrameRate::new(high).ok_or(ParseError::InvalidFrameRate)?;
        let ticks_per_frame = TicksPerFrame::new(low).ok_or(ParseError::ZeroTicksPerFrame)?;
        Ok(Self::Smpte {
            fps,
            ticks_per_frame,
        })
    }

    /// Returns the 16-bit division word as it is stored in the file header.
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
    pub(crate) kind: Kind,
    pub(crate) division: Division,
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
    /// A caller's [`Format`]: held to the rules a writer keeps.
    Authored,
    /// A read, with what it changed to make the tracks writable: a read keeps a
    /// file that breaks those rules.
    Read(Vec<ReadChange>),
}
