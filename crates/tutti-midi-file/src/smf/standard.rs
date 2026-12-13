#[cfg(doc)]
use super::Event;
use super::{
    Clock, Format, Kind, Lead, Opening, ReadRepair, Sequence, SmpteOffset, Track, check_run,
    check_smf, leads, specify_tempo_and_meter,
};
use crate::smf;
use crate::smf::{BuildError, ReadError};
use crate::smf::{Division, Measured, SmfParts, Source};
#[cfg(doc)]
use tutti_tempo::TempoMap;

/// A Standard MIDI File (SMF 1.0, RP-001), with every event it holds.
///
/// Fields are private and the tempo map is derived from the tracks (their
/// Set Tempo events), so the two never disagree; [`tracks`](Self::tracks) and
/// the accessors read it, and [`new`](Self::new) builds one and checks what
/// the format can hold.
///
/// Format 2 files keep their sequences apart, and so do those of a format above
/// 2: a format 0 or 1 file shares one timeline and a format 2 file has one per
/// track, so [`sequences`](Self::sequences) gives one [`Sequence`] over all the
/// tracks for the first and one a track for the second; only a file of one
/// timeline converts to a clip ([`to_clip`](Self::to_clip)).
///
/// A file in SMPTE time ([`Division::Smpte`]) counts its ticks in fractions
/// of a second and has no beat grid: a [`Sequence`]'s division says which a
/// file is, and only a metrical one has a tempo map of its own and a clip; an
/// SMPTE file's seconds are placed on beats over a tempo map the caller gives
/// ([`Sequence::timelines`]).
///
/// ```
/// use tutti_midi_file::Tick;
/// use tutti_midi_file::smf::{FirstTrack, Format, Meta, Division, Smf, Track};
/// use tutti_units::{Bpm, Seconds};
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_midi1::channel_voice::NoteNumber;
///
/// let track = Track::new()
///     .meta(Tick::new(0), Meta::tempo(Bpm::new(120.0).unwrap()).unwrap())
///     .note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
/// let file = Smf::new(Division::per_quarter(480), Format::Format0(FirstTrack::new(track)))?;
///
/// let again = Smf::from_bytes(&file.to_bytes())?;
/// assert_eq!(again, file);
/// let sequence = again.sequences().next().expect("a file has a sequence");
/// assert_eq!(sequence.clock().seconds_at(Tick::new(480)), Seconds::new(0.5));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Smf {
    pub(super) kind: Kind,
    pub(super) division: Division,
    pub(super) tracks: Vec<Track>,
    /// The Sequence Number and SMPTE Offset of each track, in track order.
    pub(super) openings: Vec<Opening>,
    /// The copyright notice, written as the first event of the first track.
    pub(super) copyright: Option<Box<[u8]>>,
    /// What the writer holds of the tracks: the lengths of its fields.
    measured: Measured,
    /// The clock of each timeline: one for the tracks of a format 0 or 1 file,
    /// which share one, and one per track otherwise.
    clocks: Vec<Clock>,
    /// What a read changed to make the tracks writable.
    pub(super) repairs: Vec<ReadRepair>,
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
    /// track (see [`FirstTrack`](super::FirstTrack) and [`Pattern`](super::Pattern)).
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
    /// use tutti_midi_file::smf::{Division, FirstTrack, Format, Smf, Track};
    ///
    /// let file = Smf::new(Division::per_quarter(480), Format::Format0(FirstTrack::new(Track::new())))?;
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

    /// The file of `tracks`, held to the format's rules. A file `source`d from
    /// authoring is held to the rules a writer keeps ([`check_smf`]) too: a read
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
            check_run(i, track.events(), track.end())?;
        }
        if matches!(source, Source::Authored) {
            check_smf(kind, &tracks)?;
        }
        let defaulted = specify_tempo_and_meter(kind, &mut tracks);
        let measured = smf::measure(&tracks, &leads(&tracks, &openings, copyright.as_deref()))?;
        let clocks = if kind.shares_timeline() {
            vec![Clock::new(division, &tracks)?]
        } else {
            tracks
                .iter()
                .map(|t| Clock::new(division, std::slice::from_ref(t)))
                .collect::<Result<_, _>>()?
        };
        Ok(Self {
            kind,
            division,
            tracks,
            openings,
            copyright,
            measured,
            clocks,
            repairs: match source {
                Source::Authored => Vec::new(),
                Source::Read(mut repairs) => {
                    repairs.extend(defaulted);
                    repairs.sort_by_key(ReadRepair::track);
                    repairs
                }
            },
        })
    }

    /// Reads a Standard MIDI File from `bytes`.
    ///
    /// Problems that SMF 1.0 leaves open are corrected rather than refused:
    /// events that must open a track but sit later, System Exclusive messages
    /// that never end, and a missing tempo or time signature. Each correction
    /// is listed by [`repairs`](Self::repairs).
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
    /// use tutti_midi_file::smf::{Division, FirstTrack, Format, Smf, Track};
    ///
    /// let file = Smf::new(Division::per_quarter(96), Format::Format0(FirstTrack::new(Track::new())))?;
    /// let read = Smf::from_bytes(&file.to_bytes())?;
    /// assert_eq!(read.division(), Division::per_quarter(96));
    /// assert!(read.repairs().is_empty());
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
    /// # use tutti_midi_file::smf::{FirstTrack, Format, Division, Smf, Track};
    /// let file = Smf::new(Division::per_quarter(480), Format::Format0(FirstTrack::new(Track::new())))?;
    /// assert_eq!(Smf::from_bytes(&file.to_bytes())?, file);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        smf::write(
            self.kind,
            self.division,
            &self.tracks,
            &leads(&self.tracks, &self.openings, self.copyright.as_deref()),
            &self.measured,
        )
    }

    /// The format and the tracks the file holds, as [`new`](Self::new) takes
    /// them: `Smf::new(file.division(), file.format())` is equal to `file`.
    /// It copies the tracks.
    #[must_use]
    pub fn format(&self) -> Format {
        Format::new(
            self.kind,
            &self.tracks,
            &self.openings,
            self.copyright.as_deref(),
        )
    }

    /// The division word.
    #[must_use]
    pub fn division(&self) -> Division {
        self.division
    }

    /// The file's timelines: one [`Sequence`] over all the tracks of a format
    /// 0 or 1 file, which share one, and one per track of a format 2 file (or
    /// of a format above 2), each with a tempo map of its own.
    pub fn sequences(&self) -> impl ExactSizeIterator<Item = Sequence<'_>> {
        let shared = self.kind.shares_timeline();
        self.clocks
            .iter()
            .enumerate()
            .map(move |(index, clock)| Sequence {
                clock,
                tracks: if shared {
                    &self.tracks
                } else {
                    &self.tracks[index..=index]
                },
                number: self.openings[index].number_at(index),
            })
    }

    /// The tracks, as the file has them.
    #[must_use]
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The [`Lead`]s of each track, as the writer puts them first.
    pub(crate) fn leads(&self) -> Vec<Vec<Lead>> {
        leads(&self.tracks, &self.openings, self.copyright.as_deref())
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
    /// message is closed ([`ReadRepair`] lists every case).
    ///
    /// # Default tempo and time signature
    ///
    /// A file should state its tempo and time signature, and if it does not,
    /// a reader assumes 120 beats per minute in 4/4 (SMF 1.0 section 2.2).
    /// When a track of a format 0 or 1 file, or a pattern of a format 2 file
    /// (or a track of a file with a format above 2), has none at tick 0, the
    /// reader adds the default there and lists it
    /// ([`ReadRepair::DefaultTempo`], [`ReadRepair::DefaultTimeSignature`]).
    /// This happens for an SMPTE division too, where they have no effect.
    ///
    /// # Examples
    ///
    /// A file with no tempo gets the default one, and the read says so:
    ///
    /// ```
    /// use tutti_midi_file::smf::{Division, FirstTrack, Format, ReadRepair, Smf, Track};
    ///
    /// // A header and one empty track, written by hand, with no Set Tempo.
    /// let mut bytes = Vec::from(*b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0");
    /// bytes.extend_from_slice(b"MTrk\0\0\0\x04\0\xFF\x2F\0");
    /// let file = Smf::from_bytes(&bytes)?;
    /// assert!(file.repairs().iter().any(|r| matches!(r, ReadRepair::DefaultTempo { .. })));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn repairs(&self) -> &[ReadRepair] {
        &self.repairs
    }

    /// The file's copyright notice as the file stores it (no encoding is
    /// declared), if it has one: the first event of the first track (SMF 1.0
    /// section 3.3).
    #[must_use]
    pub fn copyright_notice(&self) -> Option<&[u8]> {
        self.copyright.as_deref()
    }

    /// The Sequence Number of track `track`, if it has one: the lead's in a
    /// file of one timeline, a pattern's otherwise. `None` for no such track
    /// or number; the sequence views number a track with none by its place.
    #[must_use]
    pub fn sequence_number(&self, track: usize) -> Option<u16> {
        self.openings.get(track)?.number
    }

    /// The SMPTE time track `track` starts at: its SMPTE Offset. A file of one
    /// timeline holds only the lead's: in a format 1 file the offset is stored
    /// with the tempo map and "has no meaning in any of the other tracks"
    /// (SMF 1.0 section 3.3). `None` for no such track or offset.
    #[must_use]
    pub fn smpte_offset(&self, track: usize) -> Option<SmpteOffset> {
        self.openings.get(track)?.smpte_start
    }
}
