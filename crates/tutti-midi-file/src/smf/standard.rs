use super::{
    Kind, OpeningFields, Sequence, Time, check_smf, check_track, opening_events,
    specify_tempo_and_meter,
};
use crate::smf;
use crate::smf::header::Division;
use crate::smf::header::Format;
use crate::smf::meta::SmpteOffset;
use crate::smf::read::{BuildError, ReadError};
#[cfg(doc)]
use crate::smf::track::Event;
use crate::smf::track::Track;
use crate::smf::{Measured, SmfParts, Source};
use crate::smf::{meta, read};
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
#[cfg(doc)]
use tutti_tempo::TempoMap;

/// A Standard MIDI File kept in memory (SMF 1.0, RP-001).
///
/// Create one with [`Smf::new`] or read one with [`Smf::from_bytes`], and
/// write it with [`Smf::to_bytes`]. A file has a *format* that says how its
/// tracks relate: format 0 is one track, format 1 is several tracks played
/// together, format 2 is several independent patterns. Read events with
/// [`tracks`](Self::tracks) and time with [`sequences`](Self::sequences): a
/// format 0 or 1 file has one sequence, a format 2 file one per track. The
/// tempo map is derived from the tracks' Set Tempo events, so the two never
/// disagree.
///
/// A file whose division counts SMPTE frames ([`Division::Smpte`]) has no
/// beats and no tempo map of its own: its seconds are placed on beats over a
/// tempo map you give ([`Sequence::timelines`]). Only a file whose tracks share
/// one timeline and whose division is ticks per quarter note can be converted
/// with [`to_clip`](Self::to_clip).
///
/// ```
/// use tutti_midi_file::Tick;
/// use tutti_midi_file::Smf;
/// use tutti_midi_file::smf::meta;
/// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
/// use tutti_midi_file::smf::track::Track;
/// use tutti_units::{Bpm, Seconds};
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_midi1::channel_voice::NoteNumber;
///
/// let track = Track::new()
///     .meta(Tick::new(0), meta::Event::tempo(Bpm::new(120.0).unwrap()).unwrap())
///     .note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
/// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
///
/// let again = Smf::from_bytes(&file.to_bytes())?;
/// assert_eq!(again, file);
/// let sequence = again.sequences().next().expect("a file has a sequence");
/// assert_eq!(sequence.time().seconds_at(Tick::new(480)), Seconds::new(0.5));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Smf {
    pub(super) kind: Kind,
    pub(super) division: Division,
    pub(super) tracks: Vec<Track>,
    /// The Sequence Number and SMPTE Offset of each track, in track order.
    pub(super) openings: Vec<OpeningFields>,
    /// The copyright notice, written as the first event of the first track.
    pub(super) copyright: Option<Box<[u8]>>,
    /// What the writer holds of the tracks: the lengths of its fields.
    measured: Measured,
    /// The time of each timeline: one for the tracks of a format 0 or 1 file,
    /// which share one, and one per track otherwise.
    times: Vec<Time>,
    /// What a read changed to make the tracks writable.
    pub(super) read_changes: Vec<read::Change>,
}

/// Two files are equal when their format, division and tracks are; the tempo
/// maps are derived from the tracks and the report of a read is not part of
/// the file.
impl PartialEq for Smf {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.division == other.division
            && self.tracks == other.tracks
            && self.openings == other.openings
            && self.copyright == other.copyright
    }
}

impl Eq for Smf {}

impl Smf {
    /// Creates a Standard MIDI File with `division` and the tracks in `format`.
    ///
    /// The variant of `format` chooses the file format (0, 1 or 2). Each
    /// format also decides where the Sequence Number, SMPTE Offset and
    /// copyright notice go: they belong to the file or the pattern, not to a
    /// track (see [`FirstTrack`](super::header::FirstTrack) and [`Pattern`](super::header::Pattern)).
    ///
    /// A file should state its tempo and time signature (SMF 1.0 section
    /// 2.2). If the first track of a format 0 or 1 file, or a pattern of a
    /// format 2 file, has no Set Tempo or no Time Signature at tick 0, this
    /// adds the default there: 120 beats per minute, and 4/4 with 24 MIDI
    /// clocks per click and eight 32nd notes per quarter note. A program that
    /// reads the file then assumes the same values as this one. The added
    /// events are in [`tracks`](Self::tracks). A file with an SMPTE division
    /// gets them too, though they have no effect there.
    ///
    /// # Errors
    ///
    /// Returns a [`BuildError`] if the tracks cannot be written as a valid
    /// file: there is no track or there are more than 65535, two events are
    /// more than 2^28 ticks apart, an event or the file is longer than the
    /// format's length fields hold, a divided System Exclusive message does
    /// not end in `F7` or has a channel message between its packets, a Set
    /// Tempo or Time Signature is outside the first track of a format 1 file,
    /// or the tempo events cannot form a [`TempoMap`]. The error names the
    /// track and tick. The last two are stricter than SMF 1.0, which only
    /// recommends them.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(Track::new())))?;
    /// // The default tempo and time signature were added at tick 0.
    /// assert_eq!(file.tracks()[0].events().len(), 2);
    /// let bytes = file.to_bytes();
    /// assert_eq!(&bytes[..4], b"MThd");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use = "an Err means no file was built"]
    pub fn new(division: Division, format: Format) -> Result<Self, BuildError> {
        Self::build(format.into_parts(division))
    }

    /// The file of `tracks`, bound by the format's rules. A file `source`d from
    /// authoring is bound by the rules a writer keeps ([`check_smf`]) too: a read
    /// keeps a file that breaks them, and lists what it repaired.
    fn build(parts: SmfParts) -> Result<Self, BuildError> {
        let SmfParts {
            kind,
            division,
            mut tracks,
            openings,
            copyright,
            source,
        } = parts;
        if tracks.is_empty() {
            return Err(BuildError::NoTracks);
        }
        if tracks.len() > usize::from(u16::MAX) {
            return Err(BuildError::TooManyTracks {
                tracks: tracks.len(),
            });
        }
        for (i, track) in tracks.iter().enumerate() {
            check_track(i, track.events(), track.end_of_track())?;
        }
        if matches!(source, Source::Authored) {
            check_smf(kind, &tracks)?;
        }
        let defaulted = specify_tempo_and_meter(kind, &mut tracks);
        let measured = smf::measure(
            &tracks,
            &opening_events(&tracks, &openings, copyright.as_deref()),
        )?;
        let times = if kind.shares_timeline() {
            vec![Time::new(division, &tracks)?]
        } else {
            tracks
                .iter()
                .map(|t| Time::new(division, core::slice::from_ref(t)))
                .collect::<Result<_, _>>()?
        };
        Ok(Self {
            kind,
            division,
            tracks,
            openings,
            copyright,
            measured,
            times,
            read_changes: match source {
                Source::Authored => Vec::new(),
                Source::Read(mut read_changes) => {
                    read_changes.extend(defaulted);
                    read_changes.sort_by_key(read::Change::track);
                    read_changes
                }
            },
        })
    }

    /// Reads a Standard MIDI File from `bytes`.
    ///
    /// Problems that SMF 1.0 leaves open are corrected rather than refused:
    /// events that must open a track but sit later, System Exclusive messages
    /// that never end, and a missing tempo or time signature. Each correction
    /// is listed by [`read_changes`](Self::read_changes).
    ///
    /// # Errors
    ///
    /// - [`ReadError::Parse`] if the bytes are not a valid file: malformed,
    ///   cut off before the end, or with a division of zero. The error names
    ///   the track and the byte offset.
    /// - [`ReadError::Tracks`] if the tempo events cannot form a
    ///   [`TempoMap`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// let file = Smf::new(Division::per_quarter_note(96), Format::Format0(FirstTrack::new(Track::new())))?;
    /// let read = Smf::from_bytes(&file.to_bytes())?;
    /// assert_eq!(read.division(), Division::per_quarter_note(96));
    /// assert!(read.read_changes().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ReadError> {
        Ok(Self::build(smf::read(bytes)?)?)
    }

    /// Returns the file as bytes.
    ///
    /// Reading the bytes gives a file equal to this one. The bytes can differ
    /// from those of the file this one was read from, because the writer
    /// chooses its own running status and delta-time encoding. Building the
    /// file already checked everything the writer needs, so this cannot fail.
    /// Storing the bytes is up to the caller.
    ///
    /// ```
    /// # use tutti_midi_file::Smf;
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(Track::new())))?;
    /// assert_eq!(Smf::from_bytes(&file.to_bytes())?, file);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        smf::write(
            self.kind,
            self.division,
            &self.tracks,
            &opening_events(&self.tracks, &self.openings, self.copyright.as_deref()),
            &self.measured,
        )
    }

    /// Returns a [`Format`] holding the file's format and a copy of its tracks.
    ///
    /// Change it and pass it to [`Smf::new`] with [`division`](Self::division)
    /// to build a modified file.
    #[must_use]
    pub fn format(&self) -> Format {
        Format::new(
            self.kind,
            &self.tracks,
            &self.openings,
            self.copyright.as_deref(),
        )
    }

    /// Returns the file's [`Division`]: ticks per quarter note, or an SMPTE
    /// frame rate and ticks per frame.
    #[must_use]
    pub fn division(&self) -> Division {
        self.division
    }

    /// Returns the file's timelines.
    ///
    /// A format 0 or 1 file has one [`Sequence`] covering all its tracks,
    /// because they play together. A format 2 file has one per track, each with
    /// its own tempo map.
    pub fn sequences(&self) -> impl ExactSizeIterator<Item = Sequence<'_>> {
        let shared = self.kind.shares_timeline();
        self.times
            .iter()
            .enumerate()
            .map(move |(index, time)| Sequence {
                time,
                tracks: if shared {
                    &self.tracks
                } else {
                    &self.tracks[index..=index]
                },
                number: self.openings[index].number_at(index),
            })
    }

    /// Returns the tracks in file order.
    #[must_use]
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The [`meta::Opening`]s of each track, as the writer puts them first.
    pub(crate) fn openings(&self) -> Vec<Vec<meta::Opening>> {
        opening_events(&self.tracks, &self.openings, self.copyright.as_deref())
    }

    /// Returns the corrections the reader made so the file could be written
    /// back, in track order.
    ///
    /// The list is empty for a file built with [`new`](Self::new) and for a
    /// file that already followed the rules.
    ///
    /// # What is corrected
    ///
    /// SMF 1.0 requires certain events to be at the start of a track
    /// (Sequence Number, Track Name, SMPTE Offset, copyright notice), and
    /// every System Exclusive message to end with `F7`, but it does not say
    /// what a reader does with a file that breaks this. This crate accepts
    /// such a file, fixes the problem and records it here. A misplaced event
    /// is moved into its field or dropped, and an unfinished System Exclusive
    /// message is closed ([`read::Change`] lists every case).
    ///
    /// # Default tempo and time signature
    ///
    /// A file should state its tempo and time signature, and if it does not,
    /// a reader assumes 120 beats per minute in 4/4 (SMF 1.0 section 2.2).
    /// When a track of a format 0 or 1 file, or a pattern of a format 2 file
    /// (or a track of a file with a format above 2), has none at tick 0, the
    /// reader adds the default there and lists it
    /// ([`read::Change::DefaultTempo`], [`read::Change::DefaultTimeSignature`]).
    /// This happens for an SMPTE division too, where they have no effect.
    ///
    /// # Examples
    ///
    /// A file with no tempo gets the default one, and the read says so:
    ///
    /// ```
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::read;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// // A header and one empty track, written by hand, with no Set Tempo.
    /// let mut bytes = Vec::from(*b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0");
    /// bytes.extend_from_slice(b"MTrk\0\0\0\x04\0\xFF\x2F\0");
    /// let file = Smf::from_bytes(&bytes)?;
    /// assert!(file.read_changes().iter().any(|r| matches!(r, read::Change::DefaultTempo { .. })));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn read_changes(&self) -> &[read::Change] {
        &self.read_changes
    }

    /// Returns the copyright notice as raw bytes (the format does not name a
    /// text encoding), or `None` if the file has none.
    #[must_use]
    pub fn copyright_notice(&self) -> Option<&[u8]> {
        self.copyright.as_deref()
    }

    /// Returns the Sequence Number of track `track` (counting from 0), or
    /// `None` if there is no such track or it has none.
    ///
    /// In a format 0 or 1 file only the first track can have one.
    #[must_use]
    pub fn sequence_number(&self, track: usize) -> Option<u16> {
        self.openings.get(track)?.number
    }

    /// Returns the SMPTE time at which track `track` starts, or `None` if
    /// there is no such track or it has no SMPTE Offset.
    ///
    /// In a format 1 file only the first track can have one: it is stored with
    /// the tempo map and "has no meaning in any of the other tracks" (SMF 1.0
    /// section 3.3).
    #[must_use]
    pub fn smpte_offset(&self, track: usize) -> Option<SmpteOffset> {
        self.openings.get(track)?.smpte_start
    }
}
