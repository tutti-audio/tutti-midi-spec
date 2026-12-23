use super::Tick;
#[cfg(doc)]
use crate::Smf;
use crate::smf::MetaType;
use crate::smf::meta::SmpteOffset;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// One of the four meta events that must open an SMF track: Sequence Number,
/// Track Name, SMPTE Offset or copyright notice (SMF 1.0 section 3.3).
///
/// This crate stores them as fields of the track or file rather than as
/// events, so they cannot end up later in the track. A [`Change`] names the
/// one it changed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Opening {
    /// `FF 00 02 ssss`: the number of the track's sequence
    /// ([`FirstTrack::sequence_number`](crate::smf::header::FirstTrack::sequence_number), [`Pattern::sequence_number`](crate::smf::header::Pattern::sequence_number)).
    SequenceNumber(u16),
    /// `FF 03`: the sequence or track name, as the file stores it ([`Track::named`](crate::smf::track::Track::named)).
    SequenceTrackName(Box<[u8]>),
    /// `FF 54 05 hr mn se fr ff`: the SMPTE time the track starts at
    /// ([`FirstTrack::smpte_offset`](crate::smf::header::FirstTrack::smpte_offset), [`Pattern::smpte_offset`](crate::smf::header::Pattern::smpte_offset)).
    SmpteOffset(SmpteOffset),
    /// `FF 02`: the copyright notice, as the file stores it
    /// ([`FirstTrack::copyright_notice`](crate::smf::header::FirstTrack::copyright_notice)).
    CopyrightNotice(Box<[u8]>),
}

impl Opening {
    /// The meta event's type byte and data.
    pub(crate) fn wire(&self) -> (u8, Vec<u8>) {
        match self {
            Self::SequenceNumber(number) => (
                MetaType::SequenceNumber.get(),
                number.to_be_bytes().to_vec(),
            ),
            Self::SequenceTrackName(name) => (MetaType::TrackName.get(), name.to_vec()),
            Self::SmpteOffset(offset) => (MetaType::SmpteOffset.get(), offset.to_wire().to_vec()),
            Self::CopyrightNotice(notice) => (MetaType::Copyright.get(), notice.to_vec()),
        }
    }
}

/// What a read did to an [`Opening`] event that was not placed as SMF 1.0 section
/// 3.3 requires ([`Change::Opening`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Placement {
    /// The event was at tick 0 but not first in its track (for example a Track
    /// Name after a note). It is now the track's field and is written first.
    Moved,
    /// The event came after tick 0, or a Sequence Number or SMPTE Offset came
    /// after a nonzero delta time or a sounding event. It is dropped.
    Late,
    /// The track already had an event of this kind; the later one is dropped.
    Duplicate,
    /// The event is only valid in the first track (a Sequence Number in a
    /// format 0 or 1 file, an SMPTE Offset in a format 1 file, a copyright
    /// notice in any file) but was in another. It is dropped.
    NotInFirstTrack,
    /// The event was longer than the format defines. SMF 1.0 section 3.3 says a
    /// reader ignores the extra bytes: the event is kept without them and they
    /// are returned here. Reported in addition to any other change to the same
    /// event.
    Truncated(Box<[u8]>),
}

/// A correction the reader made to a file it read; see [`Smf::read_changes`].
///
/// SMF 1.0 section 3.3 and section 2.1 say where these events go in a track.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Change {
    /// A [`Opening`] event the file had out of place, with the tick it was at.
    Opening {
        /// The track.
        track: usize,
        /// The tick the event was at.
        tick: Tick,
        /// The event: kept as the track's field when `placement` is
        /// [`Moved`](Placement::Moved), dropped otherwise.
        opening: Opening,
        /// What was done.
        placement: Placement,
    },
    /// The track needed a Set Tempo at tick 0 and had none, so one of 120
    /// beats per minute was added (SMF 1.0 section 2.2).
    DefaultTempo {
        /// The track.
        track: usize,
    },
    /// The track needed a Time Signature at tick 0 and had none, so 4/4 was
    /// added, with 24 MIDI clocks per metronome click and eight 32nd notes per
    /// quarter note (the example in SMF 1.0 section 3.3).
    DefaultTimeSignature {
        /// The track.
        track: usize,
    },
    /// An `F0` event contained a byte of 128 or more, which a System Exclusive
    /// message cannot hold. It became an `F7` escape event ([`sysex::Event::Escape`](crate::smf::sysex::Event::Escape))
    /// holding exactly the bytes that are transmitted (the `F0`, its data and
    /// the final `F7` if there was one). The bytes written back therefore
    /// differ from the file read.
    SysExEscaped {
        /// The track.
        track: usize,
        /// The tick of the event.
        tick: Tick,
    },
    /// A split System Exclusive message was interrupted by a channel message
    /// or another `F0`, or never ended with `F7`. Its first packet became a
    /// complete message ([`sysex::Event::Complete`](crate::smf::sysex::Event::Complete); the writer adds the `F7`) and the
    /// `F7` events that followed became escape events ([`sysex::Event::Escape`](crate::smf::sysex::Event::Escape)).
    SysExClosed {
        /// The track.
        track: usize,
        /// The tick of the message's first packet.
        tick: Tick,
    },
}

impl Change {
    /// The track the change was made in.
    pub(super) fn track(&self) -> usize {
        match self {
            Self::Opening { track, .. }
            | Self::DefaultTempo { track }
            | Self::DefaultTimeSignature { track }
            | Self::SysExEscaped { track, .. }
            | Self::SysExClosed { track, .. } => *track,
        }
    }
}

/// The opening metas of a track other than its name: what a [`Pattern`](crate::smf::header::Pattern) or the
/// [`FirstTrack`](crate::smf::header::FirstTrack) holds beside its [`Track`](crate::smf::track::Track).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) struct OpeningFields {
    /// The Sequence Number.
    pub(crate) number: Option<u16>,
    /// The SMPTE Offset.
    pub(crate) smpte_start: Option<SmpteOffset>,
}

impl OpeningFields {
    /// The sequence number of the track at `index` in its file: its own, or
    /// the place it has in the file.
    pub(super) fn number_at(self, index: usize) -> u16 {
        self.number
            .unwrap_or_else(|| u16::try_from(index).unwrap_or(u16::MAX))
    }
}
