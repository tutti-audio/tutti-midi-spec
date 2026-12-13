//! What building or reading a Standard MIDI File refused: [`ReadError`]
//! and [`BuildError`].

use thiserror::Error;

use crate::smf::ParseError;
use crate::{Tick, TooLargeError};

/// Why a Standard MIDI File could not be read
/// ([`Smf::from_bytes`](crate::smf::Smf::from_bytes)).
#[derive(Error, Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadError {
    /// The bytes are not a well-formed SMF, or are cut off.
    #[error("SMF{} at byte {offset}: {cause}", std::fmt::from_fn(|f| track.map_or(Ok(()), |t| write!(f, " track {t}"))))]
    Parse {
        /// The track chunk (counted from 0, alien chunks not counted) the
        /// event is in; `None` for the header and the chunk framing.
        track: Option<usize>,
        /// The byte offset in the file where the header, chunk or event that
        /// was refused starts; for a file with fewer tracks than its header
        /// declares, the length of the file.
        offset: usize,
        /// What was wrong.
        cause: ParseError,
    },

    /// The decoded tracks are refused as the constructor refuses them: tempo
    /// events that do not make a tempo map, or a file past the format's
    /// length fields.
    #[error(transparent)]
    Tracks(#[from] BuildError),
}

/// Why the tracks cannot make a Standard MIDI File
/// ([`Smf::new`](crate::smf::Smf::new), and a read): each
/// variant is one rule of SMF 1.0, with where it was broken. A `track` is an
/// index into the list given.
///
/// [`SysExNotEnded`](Self::SysExNotEnded) and
/// [`SysExInterrupted`](Self::SysExInterrupted) are the rules of SMF 1.0 a
/// writer keeps that no type makes unwritable:
/// [`Smf::new`](crate::smf::Smf::new) refuses what breaks them. The rest
/// of section 3.3's placement is a [`Format`](crate::smf::Format)'s: the Sequence
/// Number, SMPTE Offset and copyright notice are fields of its lead track or
/// patterns, written first at tick 0, and a read makes a file keep it
/// ([`Smf::repairs`](crate::smf::Smf::repairs)). this crate's writer also
/// refuses what the specification only recommends: the format 1 tempo map
/// outside the first track
/// ([`TempoMapNotInFirstTrack`](Self::TempoMapNotInFirstTrack)).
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
    #[error("track {track}: the gap before tick {} is wider than the wire holds", at.get())]
    Gap {
        /// The track.
        track: usize,
        /// The tick the gap ends at.
        at: Tick,
    },
    /// The track ends further after its last event than the wire's delta holds.
    #[error("track {track}: ends at tick {}, too long after its last event", end.get())]
    EndTooFar {
        /// The track.
        track: usize,
        /// Where it ends.
        end: Tick,
    },
    /// A divided System Exclusive message that is never ended by a packet ending
    /// in `F7` (SMF 1.0 section 3: its last packet ends with it, so the reader
    /// knows it has read all of it).
    #[error("track {track}: the divided SysEx message at tick {} does not end in F7", at.get())]
    SysExNotEnded {
        /// The track.
        track: usize,
        /// The tick of its first packet.
        at: Tick,
    },
    /// A channel message or an `F0` event between the packets of a divided
    /// System Exclusive message (SMF 1.0 section 3: no transmittable MIDI event
    /// goes between them).
    #[error("track {track}: an event at tick {} interrupts a divided SysEx message", at.get())]
    SysExInterrupted {
        /// The track.
        track: usize,
        /// The tick of the event.
        at: Tick,
    },
    /// A Set Tempo or Time Signature in a track of a format 1 file other than
    /// the first (SMF 1.0 section 2.2: the tempo map is stored as the first
    /// track).
    #[error("track {track}: the tempo map at tick {} belongs in the first track", at.get())]
    TempoMapNotInFirstTrack {
        /// The track.
        track: usize,
        /// The tick of the event.
        at: Tick,
    },
    /// A count or length the writer cannot hold: an event past 2^28 bytes or
    /// a chunk past 4 GB is past the format's fields (SMF 1.0 section 1.1).
    #[error(transparent)]
    TooLarge(#[from] TooLargeError),
    /// The tempo events do not make a tempo map: two changes on ticks past 2^53
    /// that share one `f64` beat. A file reaches such a tick only with over 2^25
    /// events, as no gap is wider than 2^28 ticks.
    #[error("the file's tempo events do not make a tempo map")]
    Tempo(#[from] tutti_tempo::TempoError),
}

#[cfg(test)]
mod tests;
