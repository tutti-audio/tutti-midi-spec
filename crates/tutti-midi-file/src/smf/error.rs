//! What building or reading a Standard MIDI File refused: [`ReadError`]
//! and [`BuildError`].

use thiserror::Error;

use crate::Tick;
use crate::limit::TooLarge;
use crate::smf::read::ParseError;

/// Why a Standard MIDI File could not be read.
///
/// Returned by [`Smf::from_bytes`](crate::Smf::from_bytes).
#[derive(Error, Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadError {
    /// The bytes are not a valid file, or end too soon.
    #[error("SMF{} at byte {offset}: {error}", core::fmt::from_fn(|f| track.map_or(Ok(()), |t| write!(f, " track {t}"))))]
    Parse {
        /// The track (from 0) with the problem, or `None` for the header or the file's layout.
        ///
        /// Chunks of an unknown type are not counted.
        track: Option<usize>,
        /// The byte position where the bad header, chunk or event begins. For a file with fewer
        /// tracks than it declares, the file's length.
        offset: usize,
        /// What was wrong.
        error: ParseError,
    },

    /// The tracks were read but make no valid file; see [`BuildError`].
    #[error(transparent)]
    Tracks(#[from] BuildError),
}

/// Why tracks cannot be made into a Standard MIDI File.
///
/// Returned by [`Smf::new`](crate::Smf::new) and by a read. A `track` field counts from 0 in your
/// list. Most variants are rules of SMF 1.0.
///
/// [`TempoMapNotInFirstTrack`](Self::TempoMapNotInFirstTrack) is stricter than the specification,
/// which only recommends it.
///
/// The items that open a track cannot be misplaced when building, as they are fields of
/// [`FirstTrack`](crate::smf::header::FirstTrack) and [`Pattern`](crate::smf::header::Pattern). A
/// read corrects them ([`Smf::read_changes`](crate::Smf::read_changes)).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BuildError {
    /// There is no track.
    #[error("a file needs at least one track")]
    NoTracks,
    /// More tracks than the 16-bit count in the header holds.
    #[error("{tracks} tracks are more than a file's 16-bit track count")]
    TooManyTracks {
        /// The number of tracks given.
        tracks: usize,
    },
    /// Two events are further apart than a file can say (28 bits of ticks).
    #[error("track {track}: the gap before tick {} is wider than the wire holds", tick.get())]
    DeltaTimeTooLarge {
        /// The track.
        track: usize,
        /// The tick the gap ends at.
        tick: Tick,
    },
    /// The track ends further after its last event than a file can say.
    #[error("track {track}: ends at tick {}, too long after its last event", end.get())]
    EndOfTrackDeltaTimeTooLarge {
        /// The track.
        track: usize,
        /// Where it ends.
        end: Tick,
    },
    /// A split System Exclusive message has no final part ending in `F7` (SMF 1.0 section 3).
    #[error("track {track}: the divided SysEx message at tick {} does not end in F7", tick.get())]
    SysExNotEnded {
        /// The track.
        track: usize,
        /// The tick of its first part.
        tick: Tick,
    },
    /// A MIDI message or `F0` event comes between the parts of a split message (SMF 1.0 section 3).
    #[error("track {track}: an event at tick {} interrupts a divided SysEx message", tick.get())]
    SysExInterrupted {
        /// The track.
        track: usize,
        /// The tick of that event.
        tick: Tick,
    },
    /// A tempo or time signature is outside the first track of a format 1 file (SMF 1.0 section
    /// 2.2).
    #[error("track {track}: the tempo map at tick {} belongs in the first track", tick.get())]
    TempoMapNotInFirstTrack {
        /// The track.
        track: usize,
        /// The tick of the event.
        tick: Tick,
    },
    /// An event past 2^28 bytes or a chunk past 4 GB: too large for the file's length fields (SMF
    /// 1.0 section 1.1).
    #[error("a value is too large to write")]
    TooLarge,
    /// The tempo changes make no tempo map: two fall on ticks so large (past 2^53) that they are
    /// one position.
    ///
    /// This needs over 33 million events.
    #[error("the file's tempo events do not make a tempo map")]
    Tempo(#[from] tutti_tempo::TempoError),
}

impl From<TooLarge> for BuildError {
    fn from(_: TooLarge) -> Self {
        Self::TooLarge
    }
}

#[cfg(test)]
mod tests;
