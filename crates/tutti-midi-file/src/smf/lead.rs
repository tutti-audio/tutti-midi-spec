#[cfg(doc)]
use super::{Event, FirstTrack, Pattern, Smf, SysEx, Track};
use super::{SmpteOffset, Tick};
use crate::smf::MetaType;

/// One of the four meta events that open an SMF track (SMF 1.0 section 3.3),
/// each a field of its file or track and so never an event placed late: a Sequence
/// Number, a Track Name, an SMPTE Offset and a copyright notice. A
/// [`ReadRepair`] names the one it changed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Lead {
    /// `FF 00 02 ssss`: the number of the track's sequence
    /// ([`FirstTrack::sequence_number`], [`Pattern::sequence_number`]).
    SequenceNumber(u16),
    /// `FF 03`: the track's name, as the file stores it ([`Track::named`]).
    TrackName(Box<[u8]>),
    /// `FF 54 05 hr mn se fr ff`: the SMPTE time the track starts at
    /// ([`FirstTrack::smpte_offset`], [`Pattern::smpte_offset`]).
    SmpteOffset(SmpteOffset),
    /// `FF 02`: the copyright notice, as the file stores it
    /// ([`FirstTrack::copyright_notice`]).
    Copyright(Box<[u8]>),
}

impl Lead {
    /// The meta event's type byte and data.
    pub(crate) fn wire(&self) -> (u8, Vec<u8>) {
        match self {
            Self::SequenceNumber(number) => (
                MetaType::SequenceNumber.get(),
                number.to_be_bytes().to_vec(),
            ),
            Self::TrackName(name) => (MetaType::TrackName.get(), name.to_vec()),
            Self::SmpteOffset(offset) => (MetaType::SmpteOffset.get(), offset.to_wire().to_vec()),
            Self::Copyright(notice) => (MetaType::Copyright.get(), notice.to_vec()),
        }
    }
}

/// What a read did to a [`Lead`] event that was not as SMF 1.0 section 3.3 has
/// it ([`ReadRepair::Lead`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LeadRepair {
    /// The event was at tick 0 but not at the start of its track (a Track
    /// Name after a channel message, a copyright notice after a SysEx): it
    /// became the track's field and is written first.
    Moved,
    /// The event was after tick 0, or a Sequence Number or SMPTE Offset after
    /// a nonzero delta-time or a transmittable event: it is dropped.
    Late,
    /// The track already had one of its kind: the later is dropped.
    Duplicate,
    /// A Sequence Number outside the first track of a format 0 or 1 file, an
    /// SMPTE Offset outside the first track of a format 1 file, or a copyright
    /// notice outside the first track: it is dropped.
    NotInFirstTrack,
    /// A Sequence Number or SMPTE Offset longer than the bytes it defines (SMF
    /// 1.0 section 3.3: a program ignores everything past what it knows): the
    /// event is kept as the track's field, these bytes past its own are
    /// dropped. Listed beside the event's own entry when it is also misplaced.
    Truncated(Box<[u8]>),
}

/// One change a read made to the file so that it can be written
/// ([`Smf::repairs`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadRepair {
    /// A [`Lead`] event the file had out of place, with the tick it was at.
    Lead {
        /// The track.
        track: usize,
        /// The tick the event was at.
        at: Tick,
        /// The event: kept as the track's field when `placement` is
        /// [`Moved`](LeadRepair::Moved), dropped otherwise.
        lead: Lead,
        /// What was done.
        placement: LeadRepair,
    },
    /// The track held the tempo map or a timeline of its own and had no Set
    /// Tempo at tick 0 (SMF 1.0 section 2.2: a file specifies its tempo): the
    /// reader's 120 beats a minute was inserted as the track's tempo.
    DefaultTempo {
        /// The track.
        track: usize,
    },
    /// The track had no Time Signature at tick 0: 4/4 was inserted, with the
    /// 24 clocks a click and 8 32nd notes to the quarter of section 3.3's example.
    DefaultTimeSignature {
        /// The track.
        track: usize,
    },
    /// An `F0` event with a byte of 128 or more, which no [`SysEx`] holds: it
    /// became the [`Escape`](SysEx::Escape) of the bytes it transmits, the
    /// `F0`, its data and the `F7` it ends with if it has one. A write keeps
    /// the bytes transmitted but not the file's own: the event is written as
    /// an `F7` escape whose data starts with the `F0`.
    SysExEscaped {
        /// The track.
        track: usize,
        /// The tick of the event.
        at: Tick,
    },
    /// A divided System Exclusive message that was interrupted by a channel
    /// message or another `F0` event, or never ended in `F7`: its first packet
    /// became a [`SysEx::Complete`] message, the `F7` the writer adds ending
    /// it. The `F7` events that followed are [`Escape`](SysEx::Escape)s.
    SysExClosed {
        /// The track.
        track: usize,
        /// The tick of the message's first packet.
        at: Tick,
    },
}

impl ReadRepair {
    /// The track the change was made in.
    pub(super) fn track(&self) -> usize {
        match self {
            Self::Lead { track, .. }
            | Self::DefaultTempo { track }
            | Self::DefaultTimeSignature { track }
            | Self::SysExEscaped { track, .. }
            | Self::SysExClosed { track, .. } => *track,
        }
    }
}

/// The opening metas of a track other than its name: what a [`Pattern`] or the
/// [`FirstTrack`] holds beside its [`Track`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) struct Opening {
    /// The Sequence Number.
    pub(crate) number: Option<u16>,
    /// The SMPTE Offset.
    pub(crate) smpte_start: Option<SmpteOffset>,
}

impl Opening {
    /// The sequence number of the track at `index` in its file: its own, or
    /// the place it has in the file.
    pub(super) fn number_at(self, index: usize) -> u16 {
        self.number
            .unwrap_or_else(|| u16::try_from(index).unwrap_or(u16::MAX))
    }
}
