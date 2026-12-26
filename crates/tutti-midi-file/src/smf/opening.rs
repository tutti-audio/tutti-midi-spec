use super::Tick;
#[cfg(doc)]
use crate::Smf;
use crate::smf::MetaType;
use crate::smf::meta::SmpteOffset;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// One of the four items that must open a track.
///
/// They are Sequence Number, Track Name, SMPTE Offset and copyright notice (SMF 1.0 section 3.3).
/// This crate keeps them as fields, so they cannot end up later in a track. A [`Change`] names the
/// one it moved or dropped.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Opening {
    /// `FF 00 02 ssss`: the number of the track's sequence
    /// ([`FirstTrack::sequence_number`](crate::smf::header::FirstTrack::sequence_number),
    /// [`Pattern::sequence_number`](crate::smf::header::Pattern::sequence_number)).
    SequenceNumber(u16),
    /// `FF 03`: the name of the song or track ([`Track::named`](crate::smf::track::Track::named)).
    SequenceTrackName(Box<[u8]>),
    /// `FF 54 05 hr mn se fr ff`: the clock time the track starts at
    /// ([`FirstTrack::smpte_offset`](crate::smf::header::FirstTrack::smpte_offset)).
    SmpteOffset(SmpteOffset),
    /// `FF 02`: the copyright notice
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

/// What a read did with an opening item that was in the wrong place.
///
/// See [`Change::Opening`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Placement {
    /// It was at tick 0 but not first. It is now the track's field and is written first.
    Moved,
    /// It came after tick 0, or a number or start time came after a note or a gap. It is dropped.
    Late,
    /// The track already had one. The later one is dropped.
    Duplicate,
    /// It belongs in the first track only and was in another. It is dropped.
    ///
    /// This covers a Sequence Number in a format 0 or 1 file, an SMPTE Offset in a format 1 file,
    /// and a copyright notice anywhere.
    NotInFirstTrack,
    /// It was longer than the format defines. It is kept without the extra bytes, which are here.
    ///
    /// SMF 1.0 section 3.3 says a reader ignores them. This is reported besides any other change to
    /// the same event.
    Truncated(Box<[u8]>),
}

/// A correction a read made so the file can be written back.
///
/// See [`Smf::read_changes`]. SMF 1.0 sections 2.1 and 3.3 say where these events go.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Change {
    /// An opening item was out of place.
    Opening {
        /// The track.
        track: usize,
        /// The tick it was at.
        tick: Tick,
        /// The item: kept as the track's field if `placement` is [`Moved`](Placement::Moved), else
        /// dropped.
        opening: Opening,
        /// What was done.
        placement: Placement,
    },
    /// The track had no tempo at tick 0, so 120 beats per minute was added (SMF 1.0 section 2.2).
    DefaultTempo {
        /// The track.
        track: usize,
    },
    /// The track had no time signature at tick 0, so 4/4 was added.
    ///
    /// It has 24 MIDI clocks per click and eight 32nd notes per quarter note (the example in SMF
    /// 1.0 section 3.3).
    DefaultTimeSignature {
        /// The track.
        track: usize,
    },
    /// A System Exclusive event contained a byte of 128 or more.
    ///
    /// A message cannot hold one, so it became an [`Escape`](crate::smf::sysex::Event::Escape) of
    /// exactly the bytes sent: the `F0`, the data and the `F7` if there was one. The bytes written
    /// back differ from the file read.
    SysExEscaped {
        /// The track.
        track: usize,
        /// The tick of the event.
        tick: Tick,
    },
    /// A split System Exclusive message was never finished.
    ///
    /// It was interrupted by a channel message or another `F0`, or had no final `F7`. Its first
    /// part became a [`Complete`](crate::smf::sysex::Event::Complete) message, and later parts
    /// became [`Escape`](crate::smf::sysex::Event::Escape) events.
    SysExClosed {
        /// The track.
        track: usize,
        /// The tick of the message's first part.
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

/// The opening metas of a track other than its name: what a
/// [`Pattern`](crate::smf::header::Pattern) or the [`FirstTrack`](crate::smf::header::FirstTrack)
/// holds beside its [`Track`](crate::smf::track::Track).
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
