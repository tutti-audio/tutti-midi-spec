use super::{Kind, OpeningFields};
#[cfg(doc)]
use crate::Smf;
use crate::smf::header::Division;
use crate::smf::header::UnknownFormat;
use crate::smf::meta;
use crate::smf::meta::SmpteOffset;
#[cfg(doc)]
use crate::smf::read::BuildError;
use crate::smf::track::Track;
use crate::smf::{SmfParts, Source};
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

/// The first track of a format 0 or 1 file together with the file-wide
/// information SMF 1.0 stores in it: copyright notice, Sequence Number and SMPTE
/// Offset (section 3.3).
///
/// Add them with the builder methods. They are written at tick 0 before the
/// track's other events, in the order copyright notice, Sequence Number, Track
/// Name, SMPTE Offset. Use it in [`Format::Format0`] and [`Format::Format1`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FirstTrack {
    track: Track,
    opening: OpeningFields,
    copyright: Option<Box<[u8]>>,
}

impl FirstTrack {
    /// Creates a first track from `track`, with its events and name and no
    /// copyright notice, Sequence Number or SMPTE Offset. Add them with
    /// [`sequence_number`](Self::sequence_number),
    /// [`smpte_offset`](Self::smpte_offset) and
    /// [`copyright_notice`](Self::copyright_notice).
    #[must_use]
    pub fn new(track: Track) -> Self {
        Self {
            track,
            opening: OpeningFields::default(),
            copyright: None,
        }
    }

    /// The file's Sequence Number is `number` (replacing the one it has),
    /// written at tick 0 where SMF 1.0 section 3.3 puts it: a format 0 or 1
    /// file holds one sequence, whose number is in its first track.
    #[must_use]
    pub fn sequence_number(mut self, number: u16) -> Self {
        self.opening.number = Some(number);
        self
    }

    /// The file starts at the SMPTE time `offset` (replacing the one it has):
    /// its SMPTE Offset is written at tick 0, where SMF 1.0 section 3.3 says
    /// it belongs, and in a format 1 file it is stored with the tempo map.
    #[must_use]
    pub fn smpte_offset(mut self, offset: SmpteOffset) -> Self {
        self.opening.smpte_start = Some(offset);
        self
    }

    /// Sets the copyright notice, written as the file's first event at tick 0
    /// (SMF 1.0 section 3.3). Calling it again appends the new text on a new
    /// line, because a file holds one notice.
    #[must_use]
    pub fn copyright_notice(mut self, notice: &str) -> Self {
        self.copyright = Some(append_notice(self.copyright.take(), notice));
        self
    }
}

/// One independent pattern of a format 2 file: a [`Track`] with its own
/// Sequence Number and SMPTE Offset (SMF 1.0 section 3.3).
///
/// They are written at tick 0 before the track's other events.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pattern {
    track: Track,
    opening: OpeningFields,
}

impl Pattern {
    /// The pattern `track`, numbered by its place in the file until
    /// [`sequence_number`](Self::sequence_number).
    #[must_use]
    pub fn new(track: Track) -> Self {
        Self {
            track,
            opening: OpeningFields::default(),
        }
    }

    /// The pattern's Sequence Number is `number` (replacing the one it has),
    /// which a Cue message in a song refers to.
    #[must_use]
    pub fn sequence_number(mut self, number: u16) -> Self {
        self.opening.number = Some(number);
        self
    }

    /// The pattern starts at the SMPTE time `offset` (replacing the one it
    /// has).
    #[must_use]
    pub fn smpte_offset(mut self, offset: SmpteOffset) -> Self {
        self.opening.smpte_start = Some(offset);
        self
    }
}

/// Which SMF format a file uses, together with its tracks.
///
/// [`Format0`](Self::Format0) is one track, [`Format1`](Self::Format1) is
/// several tracks that share one timeline, the first holding the tempo changes,
/// and [`Format2`](Self::Format2) is independent patterns (SMF 1.0 section
/// 2.1). Pass it to [`Smf::new`]; [`Smf::format`] gives back the value a file
/// was built with. Each format holds the Sequence Number, SMPTE Offset and
/// copyright notice only where the specification allows them, so none can be
/// misplaced.
///
/// # Examples
///
/// ```
/// use tutti_midi_file::Smf;
/// use tutti_midi_file::smf::header::{Division, FirstTrack, Format, Pattern};
/// use tutti_midi_file::smf::track::Track;
///
/// let first = FirstTrack::new(Track::new().named("Conductor")).copyright_notice("(c) 2026");
/// let one_timeline = Smf::new(
///     Division::per_quarter_note(480),
///     Format::Format1 { first, tracks: vec![Track::new()] },
/// )?;
/// assert_eq!(one_timeline.copyright_notice(), Some(&b"(c) 2026"[..]));
/// assert_eq!(one_timeline.sequences().len(), 1);
///
/// let patterns = vec![Pattern::new(Track::new()), Pattern::new(Track::new())];
/// let independent = Smf::new(
///     Division::per_quarter_note(480),
///     Format::Format2 { copyright_notice: None, patterns, unknown: None },
/// )?;
/// assert_eq!(independent.sequences().len(), 2);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// Format 0: one track holding everything.
    Format0(FirstTrack),
    /// Format 1: simultaneous tracks of one timeline. `first` is the first
    /// track, which holds the file's Sequence Number, SMPTE Offset and
    /// copyright notice and, by this crate's rule
    /// ([`BuildError::TempoMapNotInFirstTrack`]), all the tempo changes.
    Format1 {
        /// The first track.
        first: FirstTrack,
        /// The tracks after it.
        tracks: Vec<Track>,
    },
    /// Format 2: independent sequences, each with its own timeline. A format
    /// word above 2 is read as format 2 (SMF 1.0 section 2.1 lets a reader
    /// take an unknown format as 1 or 2), each track its own pattern.
    Format2 {
        /// The copyright notice of the file as it is stored, written as the
        /// first event of the first pattern (SMF 1.0 section 3.3). Notices of
        /// several pieces go together in this one.
        copyright_notice: Option<Box<[u8]>>,
        /// The patterns, in file order.
        patterns: Vec<Pattern>,
        /// The format word when it is above 2, which the file is written back
        /// with; `None` for the defined format 2.
        unknown: Option<UnknownFormat>,
    },
}

impl Format {
    /// The parts of a file of `division` holding these tracks: the format, the
    /// tracks in file order, each one's opening metas, and the notice written
    /// in the first.
    pub(super) fn into_parts(self, division: Division) -> SmfParts {
        let (kind, tracks, openings, copyright) = match self {
            Self::Format0(first) => (
                Kind::Format0,
                vec![first.track],
                vec![first.opening],
                first.copyright,
            ),
            Self::Format1 { first, tracks } => {
                let openings = vec![OpeningFields::default(); tracks.len()];
                (
                    Kind::Format1,
                    core::iter::once(first.track).chain(tracks).collect(),
                    core::iter::once(first.opening).chain(openings).collect(),
                    first.copyright,
                )
            }
            Self::Format2 {
                copyright_notice: copyright,
                patterns,
                unknown: undefined,
            } => {
                let (tracks, openings) = patterns.into_iter().map(|p| (p.track, p.opening)).unzip();
                (Kind::Format2(undefined), tracks, openings, copyright)
            }
        };
        SmfParts {
            kind,
            division,
            tracks,
            openings,
            copyright,
            source: Source::Authored,
        }
    }

    /// The format of a file holding `tracks` with these `openings` and
    /// `copyright`: the inverse of [`into_parts`](Self::into_parts).
    pub(super) fn new(
        kind: Kind,
        tracks: &[Track],
        openings: &[OpeningFields],
        copyright: Option<&[u8]>,
    ) -> Self {
        let first = || FirstTrack {
            track: tracks[0].clone(),
            opening: openings[0],
            copyright: copyright.map(Into::into),
        };
        match kind {
            Kind::Format0 => Self::Format0(first()),
            Kind::Format1 => Self::Format1 {
                first: first(),
                tracks: tracks[1..].to_vec(),
            },
            Kind::Format2(undefined) => Self::Format2 {
                copyright_notice: copyright.map(Into::into),
                patterns: tracks
                    .iter()
                    .zip(openings)
                    .map(|(track, &opening)| Pattern {
                        track: track.clone(),
                        opening,
                    })
                    .collect(),
                unknown: undefined,
            },
        }
    }
}

/// `kept` with `notice` on a new line after it.
pub(crate) fn append_notice(kept: Option<Box<[u8]>>, notice: &str) -> Box<[u8]> {
    match kept {
        Some(kept) => [&*kept, b"\n", notice.as_bytes()].concat().into(),
        None => notice.as_bytes().into(),
    }
}

/// The [`meta::Opening`]s of each track in the order the writer puts them first at tick
/// 0: the copyright notice (the first track's), the Sequence Number, the Track
/// Name, the SMPTE Offset (this crate's order, see [`Track`]).
pub(crate) fn opening_events(
    tracks: &[Track],
    openings: &[OpeningFields],
    copyright: Option<&[u8]>,
) -> Vec<Vec<meta::Opening>> {
    tracks
        .iter()
        .zip(openings)
        .enumerate()
        .map(|(index, (track, opening))| {
            [
                copyright
                    .filter(|_| index == 0)
                    .map(|notice| meta::Opening::CopyrightNotice(notice.into())),
                opening.number.map(meta::Opening::SequenceNumber),
                track.name.clone().map(meta::Opening::SequenceTrackName),
                opening.smpte_start.map(meta::Opening::SmpteOffset),
            ]
            .into_iter()
            .flatten()
            .collect()
        })
        .collect()
}
