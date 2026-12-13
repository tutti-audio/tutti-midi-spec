//! Standard MIDI File bytes: the wire half under [`StandardMidiFile`](crate::StandardMidiFile).
//!
//! [`read()`] is a `winnow` parser (private to `read.rs`, in no signature) and
//! [`write()`] a fold of pure functions, the reader's inverse. Both parse onto
//! and write from this crate's own types ([`SmfEvent`](crate::SmfEvent),
//! [`Meta`](crate::Meta)).
//!
//! # Everything here is 7-bit
//!
//! An SMF cannot express MIDI 2.0 resolution: a channel message is a
//! [`Voice1`](tutti_ump::Voice1) on a channel, with no Group, and the MIDI 2.0 side of the
//! crate (the Clip File) is a *different format*, not a wider encoding of
//! this one.
//!
//! # Truncation
//!
//! A chunk that runs past the end of the file, fewer track chunks than the
//! header declares, or a track that ends mid-event is a
//! [`SmfReadError::Parse`](crate::SmfReadError::Parse) whose cause is one of the
//! [`SmfParseError`] cut-off variants, with the track
//! and byte offset it was found at. A write the fields cannot hold is
//! [`TracksError::TooLarge`](crate::TracksError::TooLarge), refused when the
//! file is built.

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
use tutti_tempo::TempoMap;
use tutti_ump::TicksPerQuarterNote;
use tutti_units::{Beat, Seconds, Unit};

use crate::SmfParseError;
use crate::file::{Opening, ReadRepair, SmfFormat, Tick, Track};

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

    /// `tick` in quarter notes over `tempo`. A metrical tick is its fraction of
    /// a quarter note, and `tempo` is not read; an SMPTE tick is a fraction of
    /// a second ([`seconds_at`](Self::seconds_at)), which `tempo` places on
    /// a beat.
    #[must_use]
    pub fn beat_at(self, tick: Tick, tempo: &TempoMap) -> Beat {
        match self {
            Self::Metrical(ticks) => tick.beats(ticks.into()),
            Self::Smpte { .. } => tempo.beat_at_seconds(self.seconds_at(tick, tempo)),
        }
    }

    /// Seconds from the start to `tick`. A metrical tick is placed by `tempo`,
    /// each stretch between two of its steps at its own tempo. An SMPTE tick is
    /// the tick over the ticks in a second, `fps * ticks per frame`, with 29.97
    /// as 30000/1001 (the specification says "-29 corresponds to 30 drop
    /// frame"), and `tempo` is not read: a Set Tempo moves no tick.
    #[must_use]
    pub fn seconds_at(self, tick: Tick, tempo: &TempoMap) -> Seconds {
        match self {
            Self::Metrical(ticks) => tempo.seconds_at(tick.beats(ticks.into())),
            Self::Smpte {
                fps,
                ticks_per_frame,
            } => {
                let (frames, per) = SmpteFrameRate::from(fps).ratio();
                let ticks = frames * u64::from(ticks_per_frame.get());
                Seconds::new(tick.0 as f64 * per as f64 / ticks as f64)
            }
        }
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
    /// A caller's [`Layout`](crate::Layout): held to the rules a writer keeps.
    Authored,
    /// A read, with what it changed to make the tracks writable: a read keeps a
    /// file that breaks those rules.
    Read(Vec<ReadRepair>),
}
