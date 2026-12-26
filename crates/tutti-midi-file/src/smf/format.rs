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

/// The first track of a format 0 or 1 file, with what the whole file says.
///
/// The copyright notice, Sequence Number and SMPTE Offset belong there (SMF 1.0 section 3.3). Add
/// them with the methods; they are written at tick 0, ahead of the track's other events.
///
/// Use it in [`Format::Format0`] and [`Format::Format1`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FirstTrack {
    track: Track,
    opening: OpeningFields,
    copyright: Option<Box<[u8]>>,
}

impl FirstTrack {
    /// Wraps `track`, with no copyright notice, Sequence Number or SMPTE Offset.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// let first = FirstTrack::new(Track::new().named("Song"));
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(first))?;
    /// assert_eq!(file.tracks()[0].track_name(), Some("Song"));
    /// assert_eq!(file.copyright_notice(), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn new(track: Track) -> Self {
        Self {
            track,
            opening: OpeningFields::default(),
            copyright: None,
        }
    }

    /// Sets the file's number, replacing any earlier one.
    ///
    /// A format 0 or 1 file holds one sequence, whose number stands in its first track (SMF 1.0
    /// section 3.3).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// let first = FirstTrack::new(Track::new()).sequence_number(7);
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(first))?;
    /// assert_eq!(file.sequence_number(0), Some(7));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn sequence_number(mut self, number: u16) -> Self {
        self.opening.number = Some(number);
        self
    }

    /// Sets the clock time the file starts at, replacing any earlier one.
    ///
    /// It is an [`SmpteOffset`], a time as video equipment counts it (SMF 1.0 section 3.3).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::meta::SmpteOffset;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_music::{SmpteFrameRate, SmpteTimecode};
    /// use tutti_universal_sysex::machine_control::Subframes;
    ///
    /// // One hour in, at 25 frames a second.
    /// let time = SmpteTimecode::new(1, 0, 0, 0, SmpteFrameRate::Fps25).unwrap();
    /// let offset = SmpteOffset::new(time, Subframes::new(0).unwrap()).unwrap();
    /// let first = FirstTrack::new(Track::new()).smpte_offset(offset);
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(first))?;
    /// assert_eq!(file.smpte_offset(0), Some(offset));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn smpte_offset(mut self, offset: SmpteOffset) -> Self {
        self.opening.smpte_start = Some(offset);
        self
    }

    /// Sets the copyright notice, the first thing in the file.
    ///
    /// A file holds one notice, so a second call adds its text on a new line (SMF 1.0 section 3.3).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// let first = FirstTrack::new(Track::new()).copyright_notice("(c) 2026").copyright_notice("Ann");
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(first))?;
    /// assert_eq!(file.copyright_notice(), Some(&b"(c) 2026\nAnn"[..]));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn copyright_notice(mut self, notice: &str) -> Self {
        self.copyright = Some(append_notice(self.copyright.take(), notice));
        self
    }
}

/// One piece of a format 2 file: a track with its own number and start time.
///
/// The Sequence Number and SMPTE Offset are written at tick 0, ahead of the other events (SMF 1.0
/// section 3.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pattern {
    track: Track,
    opening: OpeningFields,
}

impl Pattern {
    /// Wraps `track`. Its number is its place in the file until you set one.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, Format, Pattern};
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// let patterns = vec![Pattern::new(Track::new().named("Verse")), Pattern::new(Track::new().named("Chorus"))];
    /// let format = Format::Format2 { copyright_notice: None, patterns, unknown: None };
    /// let file = Smf::new(Division::per_quarter_note(480), format)?;
    /// assert_eq!(file.tracks()[1].track_name(), Some("Chorus"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn new(track: Track) -> Self {
        Self {
            track,
            opening: OpeningFields::default(),
        }
    }

    /// Sets the pattern's number, replacing any earlier one.
    ///
    /// A Cue message in a song refers to a pattern by it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, Format, Pattern};
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// let patterns = vec![Pattern::new(Track::new()), Pattern::new(Track::new()).sequence_number(9)];
    /// let format = Format::Format2 { copyright_notice: None, patterns, unknown: None };
    /// let file = Smf::new(Division::per_quarter_note(480), format)?;
    /// let numbers: Vec<_> = file.sequences().map(|sequence| sequence.number()).collect();
    /// assert_eq!(numbers, [0, 9]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn sequence_number(mut self, number: u16) -> Self {
        self.opening.number = Some(number);
        self
    }

    /// Sets the clock time the pattern starts at, replacing any earlier one.
    ///
    /// It works as [`FirstTrack::smpte_offset`] does.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, Format, Pattern};
    /// use tutti_midi_file::smf::meta::SmpteOffset;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_music::{SmpteFrameRate, SmpteTimecode};
    /// use tutti_universal_sysex::machine_control::Subframes;
    ///
    /// // One hour in, at 25 frames a second.
    /// let time = SmpteTimecode::new(1, 0, 0, 0, SmpteFrameRate::Fps25).unwrap();
    /// let offset = SmpteOffset::new(time, Subframes::new(0).unwrap()).unwrap();
    /// let patterns = vec![Pattern::new(Track::new()).smpte_offset(offset)];
    /// let format = Format::Format2 { copyright_notice: None, patterns, unknown: None };
    /// let file = Smf::new(Division::per_quarter_note(480), format)?;
    /// assert_eq!(file.smpte_offset(0), Some(offset));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn smpte_offset(mut self, offset: SmpteOffset) -> Self {
        self.opening.smpte_start = Some(offset);
        self
    }
}

/// How the tracks of a file relate, with the tracks.
///
/// The header calls these format 0, 1 and 2 (SMF 1.0 section 2.1). Pass one to [`Smf::new`];
/// [`Smf::format`] gives it back. Each variant holds the Sequence Number, SMPTE Offset and
/// copyright notice only where the specification allows them.
///
/// # Examples
///
/// One timeline of two tracks, then two separate pieces:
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
    /// Format 0: one track holds everything.
    Format0(FirstTrack),
    /// Format 1: several tracks that play together.
    Format1 {
        /// The first track. It holds the file's number, start time and copyright notice. By this
        /// crate's rule it also holds all tempo changes ([`BuildError::TempoMapNotInFirstTrack`]).
        first: FirstTrack,
        /// The tracks after it.
        tracks: Vec<Track>,
    },
    /// Format 2: separate pieces, each with its own timeline.
    ///
    /// A format number above 2 is read as this too (SMF 1.0 section 2.1 lets a reader take an
    /// unknown format as 1 or 2).
    Format2 {
        /// The file's copyright notice, written first in the first pattern (SMF 1.0 section 3.3).
        /// Notices of several pieces go together here.
        copyright_notice: Option<Box<[u8]>>,
        /// The pieces, in file order.
        patterns: Vec<Pattern>,
        /// The format number if it is above 2, to write it back; `None` for format 2.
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
