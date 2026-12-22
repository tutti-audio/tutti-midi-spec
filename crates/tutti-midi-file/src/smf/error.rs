//! What building or reading a Standard MIDI File refused: [`ReadError`]
//! and [`BuildError`].

use thiserror::Error;

use crate::Tick;
use crate::limit::TooLarge;
use crate::smf::read::ParseError;

/// The ways reading a Standard MIDI File
/// ([`Smf::from_bytes`](crate::Smf::from_bytes)) can fail.
#[derive(Error, Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadError {
    /// The bytes are not a valid SMF or end too soon. `error` says which rule
    /// was broken; `track` and `offset` say where.
    #[error("SMF{} at byte {offset}: {error}", core::fmt::from_fn(|f| track.map_or(Ok(()), |t| write!(f, " track {t}"))))]
    Parse {
        /// The track number (from 0) the problem is in, or `None` for the file
        /// header or chunk structure. Chunks of an unknown type are not
        /// counted.
        track: Option<usize>,
        /// The position in the file, in bytes, where the refused header, chunk
        /// or event begins; for a file with fewer tracks than its header
        /// declares, the length of the file.
        offset: usize,
        /// What was wrong.
        error: ParseError,
    },

    /// The tracks were read but cannot form a valid file, for the reasons in
    /// [`BuildError`].
    #[error(transparent)]
    Tracks(#[from] BuildError),
}

/// Why a set of tracks cannot be made into a Standard MIDI File. Returned by
/// [`Smf::new`](crate::Smf::new) and by a read.
///
/// A `track` field is the index (from 0) in the list you gave. Most variants
/// are SMF 1.0 rules.
/// [`TempoMapNotInFirstTrack`](Self::TempoMapNotInFirstTrack) is stricter than
/// the specification, which only recommends keeping a format 1 file's tempo
/// changes in its first track.
///
/// The placement of the Sequence Number, SMPTE Offset and copyright notice
/// (section 3.3) cannot be broken when building, because they are fields of
/// [`FirstTrack`](crate::smf::header::FirstTrack) and
/// [`Pattern`](crate::smf::header::Pattern). A read of a file that breaks it corrects it
/// and lists the correction in [`Smf::read_changes`](crate::Smf::read_changes).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BuildError {
    /// The track list is empty.
    #[error("a file needs at least one track")]
    NoTracks,
    /// More tracks than the header's 16-bit count holds.
    #[error("{tracks} tracks are more than a file's 16-bit track count")]
    TooManyTracks {
        /// The tracks given.
        tracks: usize,
    },
    /// Two events are further apart than an SMF's delta (28 bits).
    #[error("track {track}: the gap before tick {} is wider than the wire holds", tick.get())]
    DeltaTimeTooLarge {
        /// The track.
        track: usize,
        /// The tick the gap ends at.
        tick: Tick,
    },
    /// The track ends further after its last event than the wire's delta holds.
    #[error("track {track}: ends at tick {}, too long after its last event", end.get())]
    EndOfTrackDeltaTimeTooLarge {
        /// The track.
        track: usize,
        /// Where it ends.
        end: Tick,
    },
    /// A divided System Exclusive message that is never ended by a packet ending
    /// in `F7` (SMF 1.0 section 3: its last packet ends with it, so the reader
    /// knows it has read all of it).
    #[error("track {track}: the divided SysEx message at tick {} does not end in F7", tick.get())]
    SysExNotEnded {
        /// The track.
        track: usize,
        /// The tick of its first packet.
        tick: Tick,
    },
    /// A channel message or an `F0` event between the packets of a divided
    /// System Exclusive message (SMF 1.0 section 3: no transmittable MIDI event
    /// goes between them).
    #[error("track {track}: an event at tick {} interrupts a divided SysEx message", tick.get())]
    SysExInterrupted {
        /// The track.
        track: usize,
        /// The tick of the event.
        tick: Tick,
    },
    /// A Set Tempo or Time Signature in a track of a format 1 file other than
    /// the first (SMF 1.0 section 2.2: the tempo map is stored as the first
    /// track).
    #[error("track {track}: the tempo map at tick {} belongs in the first track", tick.get())]
    TempoMapNotInFirstTrack {
        /// The track.
        track: usize,
        /// The tick of the event.
        tick: Tick,
    },
    /// A count or length the writer cannot hold: an event past 2^28 bytes or
    /// a chunk past 4 GB is past the format's fields (SMF 1.0 section 1.1).
    #[error("a value is too large to write")]
    TooLarge,
    /// The Set Tempo events cannot form a tempo map: two tempo changes fall on
    /// ticks so large (past 2^53) that they become the same position. This
    /// needs a file with over 33 million events.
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
