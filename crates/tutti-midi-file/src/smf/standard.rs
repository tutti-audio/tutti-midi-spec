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

/// A Standard MIDI File (`.mid`) kept in memory.
///
/// Read one with [`Smf::from_bytes`] or make one with [`Smf::new`], and write it with
/// [`Smf::to_bytes`] (SMF 1.0, RP-001).
///
/// A file's *format* says how its tracks relate: one track, several played together, or several
/// separate pieces. Read events with [`tracks`](Self::tracks) and time with
/// [`sequences`](Self::sequences). The tempo map comes from the tracks' tempo events, so the two
/// never disagree.
///
/// A file that counts video frames ([`Division::Smpte`]) has no beats of its own. Only a file of
/// format 0 or 1 that counts in beats converts with [`to_clip`](Self::to_clip).
///
/// # Examples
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
    /// Creates a file from a division and the tracks in `format`.
    ///
    /// The division says what a tick lasts, and the [`Format`] variant chooses format 0, 1 or 2.
    ///
    /// A file should state its tempo and time signature (SMF 1.0 section 2.2). Where the first
    /// track (each pattern, for format 2) has none at tick 0, this adds 120 beats per minute, and
    /// 4/4 with 24 clocks per click and eight 32nd notes per quarter note. The added events are in
    /// [`tracks`](Self::tracks). A frame-time file gets them too, though they do nothing there.
    ///
    /// # Errors
    ///
    /// Returns a [`BuildError`], which names the track and tick, if the tracks make no valid file:
    ///
    /// - there is no track, or more than 65535;
    /// - two events are more than 2^28 ticks apart, or a length does not fit its field;
    /// - a split System Exclusive message does not end in `F7`, or a message comes between its
    ///   parts;
    /// - a tempo or time signature is outside the first track of format 1;
    /// - the tempo events make no [`TempoMap`].
    ///
    /// The last two are stricter than SMF 1.0, which only recommends them.
    ///
    /// # Examples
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
    pub(crate) fn build(parts: SmfParts) -> Result<Self, BuildError> {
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

    /// Reads a Standard MIDI File from bytes.
    ///
    /// Some broken files are corrected rather than refused: opening items out of place, unfinished
    /// System Exclusive messages, a missing tempo or time signature.
    /// [`read_changes`](Self::read_changes) lists each correction.
    ///
    /// # Errors
    ///
    /// - [`ReadError::Parse`] if the bytes are no valid file: malformed, cut off, or with a
    ///   division of zero. It names the track and byte position.
    /// - [`ReadError::Tracks`] if the tempo events make no [`TempoMap`].
    ///
    /// # Examples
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

    /// Returns the file as bytes, ready to store.
    ///
    /// Reading them gives a file equal to this one. They may differ from the bytes it was read
    /// from, since the writer packs running status and times its own way. This cannot fail.
    ///
    /// # Examples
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

    /// Returns the file's format with a copy of its tracks.
    ///
    /// Change it and pass it to [`Smf::new`] with [`division`](Self::division) to make a changed
    /// file.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// let again = Smf::new(file.division(), file.format())?;
    /// assert_eq!(again, file);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn format(&self) -> Format {
        Format::new(
            self.kind,
            &self.tracks,
            &self.openings,
            self.copyright.as_deref(),
        )
    }

    /// Returns what a tick lasts.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// assert_eq!(file.division(), Division::per_quarter_note(480));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn division(&self) -> Division {
        self.division
    }

    /// Returns the file's timelines.
    ///
    /// A format 0 or 1 file has one [`Sequence`] over all its tracks, since they play together. A
    /// format 2 file has one per track, each with its own tempo.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// assert_eq!(file.sequences().len(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn sequences(&self) -> impl ExactSizeIterator<Item = Sequence<'_>> {
        (0..self.times.len()).map(move |index| self.sequence_at(index))
    }

    /// The first sequence, which every file has: a file has a track, and so a time.
    pub(crate) fn first_sequence(&self) -> Sequence<'_> {
        self.sequence_at(0)
    }

    fn sequence_at(&self, index: usize) -> Sequence<'_> {
        Sequence {
            time: &self.times[index],
            tracks: if self.kind.shares_timeline() {
                &self.tracks
            } else {
                &self.tracks[index..=index]
            },
            number: self.openings[index].number_at(index),
        }
    }

    /// Returns the tracks in file order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// assert_eq!(file.tracks()[0].notes().count(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The [`meta::Opening`]s of each track, as the writer puts them first.
    pub(crate) fn openings(&self) -> Vec<Vec<meta::Opening>> {
        opening_events(&self.tracks, &self.openings, self.copyright.as_deref())
    }

    /// Returns what the read corrected, in track order.
    ///
    /// SMF 1.0 puts some items at the start of a track and ends each System Exclusive message with
    /// `F7`. It does not say what a reader does otherwise, so this crate fixes the problem and
    /// lists it here ([`read::Change`]).
    ///
    /// A file without a tempo or time signature also gets the defaults, listed as
    /// [`read::Change::DefaultTempo`] and [`read::Change::DefaultTimeSignature`] (SMF 1.0 section
    /// 2.2). This happens for each timeline, including for frame time.
    ///
    /// The list is empty for a file made with [`new`](Self::new), and for one that kept the rules.
    ///
    /// # Examples
    ///
    /// A file with no tempo gets the default one, and the read says so:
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

    /// Returns the copyright notice's bytes, or `None`.
    ///
    /// The format names no text encoding.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// assert_eq!(file.copyright_notice(), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn copyright_notice(&self) -> Option<&[u8]> {
        self.copyright.as_deref()
    }

    /// Returns the Sequence Number of track `track`, counting from 0.
    ///
    /// `None` if there is no such track or it has none. In a format 0 or 1 file only the first
    /// track can have one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// assert_eq!(file.sequence_number(0), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn sequence_number(&self, track: usize) -> Option<u16> {
        self.openings.get(track)?.number
    }

    /// Returns the clock time track `track` starts at.
    ///
    /// `None` if there is no such track or it has no SMPTE Offset. In a format 1 file only the
    /// first track can have one (SMF 1.0 section 3.3).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// assert_eq!(file.smpte_offset(0), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn smpte_offset(&self, track: usize) -> Option<SmpteOffset> {
        self.openings.get(track)?.smpte_start
    }
}
