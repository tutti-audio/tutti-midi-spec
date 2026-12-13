use std::sync::Arc;

use tutti_tempo::TempoMap;

use super::{
    Layout, Lead, MetricalSequences, MetricalView, Opening, ReadRepair, SmfEvent, SmfFormat,
    SmpteOffset, SmpteSequences, SmpteView, Tick, Timebase, Track, check_run, check_smf, leads,
    specify_tempo_and_meter, tempo_map,
};
use crate::midi_file::write_bytes;
use crate::smf::SmfDivision;
use crate::{SmfReadError, TracksError, WriteError, smf};

/// A Standard MIDI File (SMF 1.0, RP-001), with every event it holds.
///
/// Fields are private and the tempo map is derived from the tracks (their
/// Set Tempo events), so the two never disagree; [`tracks`](Self::tracks) and
/// the accessors read it, and [`new`](Self::new) builds one and checks what
/// the format can hold.
///
/// Format 2 files keep their sequences apart, and so do those of a format above
/// 2: a format 0 or 1 file shares one timeline and a format 2 file has one per
/// track, so [`timebase`](Self::timebase) hands out a view that merges the
/// tracks ([`MetricalView`], [`SmpteView`]) for the first and a view of
/// independent sequences ([`MetricalSequences`], [`SmpteSequences`]) for the
/// second, and a question about one timeline is asked only of a file that has
/// one.
///
/// A file in SMPTE time ([`SmfDivision::Smpte`]) counts its ticks in fractions
/// of a second and has no beat grid: [`timebase`](Self::timebase) says which
/// a file is, and only the metrical views have beats of their own, a tempo map
/// and a clip; an SMPTE file's seconds are placed on beats over a tempo map the
/// caller gives ([`SmpteView::timelines`]).
///
/// ```
/// use tutti_midi_file::{LeadTrack, Layout, Meta, SmfDivision, StandardMidiFile, Tick, Track};
/// use tutti_units::{Bpm, Seconds};
/// use tutti_ump::{MidiChannel, NoteNumber, U7};
///
/// let track = Track::new()
///     .meta(Tick(0), Meta::tempo(Bpm::new(120.0).unwrap()).unwrap())
///     .note(Tick(0), Tick(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
/// let file = StandardMidiFile::new(SmfDivision::per_quarter(480), Layout::Format0(LeadTrack::new(track)))?;
///
/// let mut bytes = Vec::new();
/// file.write(&mut bytes)?;
/// let again = StandardMidiFile::from_bytes(&bytes)?;
/// assert_eq!(again, file);
/// let metrical = again.timebase().metrical().unwrap();
/// assert_eq!(metrical.seconds_at(Tick(480)), Seconds::new(0.5));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct StandardMidiFile {
    pub(super) format: SmfFormat,
    pub(super) division: SmfDivision,
    pub(super) tracks: Vec<Track>,
    /// The Sequence Number and SMPTE Offset of each track, in track order.
    pub(super) openings: Vec<Opening>,
    /// The copyright notice, written as the first event of the first track.
    pub(super) copyright: Option<Box<[u8]>>,
    /// One map for a file of one timeline, one per track for a format 2 file;
    /// none for SMPTE time.
    pub(super) tempo_maps: Vec<Arc<TempoMap>>,
    /// What a read changed to make the tracks writable.
    pub(super) repairs: Vec<ReadRepair>,
}

/// Two files are equal when their format, division and tracks are; the tempo
/// maps are derived from the tracks and the report of a read is not part of
/// the file.
impl PartialEq for StandardMidiFile {
    fn eq(&self, other: &Self) -> bool {
        self.format == other.format
            && self.division == other.division
            && self.tracks == other.tracks
            && self.openings == other.openings
            && self.copyright == other.copyright
    }
}

impl Eq for StandardMidiFile {}

impl StandardMidiFile {
    /// A Standard MIDI File of `division` over the tracks of `layout`, whose
    /// variant is the format.
    ///
    /// # Errors
    ///
    /// [`TracksError`] if a format 2 file has no pattern, two
    /// events are further apart than the wire's 28-bit delta, an event or the file is
    /// larger than the format's length fields hold (the error names which and
    /// where), the tempo events do not make a [`TempoMap`], or the events break
    /// a rule SMF 1.0 gives a writer: a SysEx message that does not end in `F7`
    /// or has a channel message between its packets. this crate's writer also
    /// refuses what the specification only recommends: the format 1 tempo map
    /// outside the first track. The placement of the Sequence Number, SMPTE
    /// Offset and copyright notice is the [`Layout`]'s. A file of format 3 or
    /// above cannot be authored, only written back as it was read.
    ///
    /// The file specifies its tempo and time signature (SMF 1.0 section 2.2:
    /// without them a reader assumes 120 beats a minute in 4/4): a Set Tempo
    /// and a Time Signature that no track of a format 0 or 1 file (they share
    /// one timeline) or that a format 2 pattern does not have at tick 0 are
    /// added at tick 0 of the first track or of the pattern, after the meta
    /// events that open it, as 120 BPM and 4/4 with 24 clocks a click and 8
    /// 32nd notes to the quarter. [`tracks`](Self::tracks) holds them. A file
    /// in SMPTE time gets them too, where they are inert. A format above 2
    /// cannot be authored; a read treats it as format 2, each track its own
    /// pattern, as SMF 1.0 section 2.1 lets a reader.
    #[must_use = "an Err means no file was built"]
    pub fn new(division: SmfDivision, layout: Layout) -> Result<Self, TracksError> {
        let (format, tracks, openings, copyright) = layout.into_parts();
        Self::build(format, division, tracks, openings, copyright, true)
    }

    /// The file of `tracks`, held to the format's rules. `authoring` adds
    /// the rules a writer keeps ([`check_smf`]): a read keeps a file that
    /// breaks them.
    fn build(
        format: SmfFormat,
        division: SmfDivision,
        mut tracks: Vec<Track>,
        openings: Vec<Opening>,
        copyright: Option<Box<[u8]>>,
        authoring: bool,
    ) -> Result<Self, TracksError> {
        if tracks.is_empty() {
            return Err(TracksError::NoTracks);
        }
        if tracks.len() > usize::from(u16::MAX) {
            return Err(TracksError::TooManyTracks {
                tracks: tracks.len(),
            });
        }
        for (i, track) in tracks.iter().enumerate() {
            check_run(i, track.events(), track.end())?;
        }
        if authoring {
            check_smf(format, &tracks)?;
        }
        let defaulted = specify_tempo_and_meter(format, &mut tracks);
        smf::measure(&tracks, &leads(&tracks, &openings, copyright.as_deref()))?;
        // A tempo map is a grid of quarter notes: SMPTE time has none.
        let tempo_maps = match division {
            SmfDivision::Smpte { .. } => Vec::new(),
            SmfDivision::Metrical(ticks) if format.shares_timeline() => {
                vec![tempo_map(ticks.into(), &tracks)?]
            }
            SmfDivision::Metrical(ticks) => tracks
                .iter()
                .map(|t| tempo_map(ticks.into(), std::slice::from_ref(t)))
                .collect::<Result<_, _>>()?,
        };
        Ok(Self {
            format,
            division,
            tracks,
            openings,
            copyright,
            tempo_maps,
            repairs: if authoring { Vec::new() } else { defaulted },
        })
    }

    /// Decodes a complete Standard MIDI File from `bytes`.
    ///
    /// # Errors
    ///
    /// - [`SmfReadError::Parse`] for a malformed or cut-off SMF, a zero
    ///   division included, with the track and byte offset it was found at.
    /// - [`SmfReadError::Tracks`] if the tempo events do not make a
    ///   [`TempoMap`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SmfReadError> {
        let parts = smf::read(bytes)?;
        let mut file = Self::build(
            parts.format,
            parts.division,
            parts.tracks,
            parts.openings,
            parts.copyright,
            false,
        )?;
        let defaulted = std::mem::take(&mut file.repairs);
        file.repairs = parts.repairs;
        file.repairs.extend(defaulted);
        file.repairs.sort_by_key(ReadRepair::track);
        Ok(file)
    }

    /// The file as bytes: every event written back at its tick. The
    /// constructors have checked everything the writer needs, so this cannot
    /// fail.
    fn encode(&self) -> Vec<u8> {
        smf::write(
            self.format,
            self.division,
            &self.tracks,
            &leads(&self.tracks, &self.openings, self.copyright.as_deref()),
        )
    }

    /// Writes the file to `dst` (any [`Write`](std::io::Write), such as a
    /// `&mut Vec<u8>` or an opened file): every event
    /// written back at its tick. Running status and the spelling of a Delta
    /// Clockstamp may differ from the file it was read from; a read of the
    /// result is equal to this file.
    ///
    /// The writer receives the whole file in one `write_all`. Replacing a path
    /// atomically is the app's: it writes to a temporary file and moves it into
    /// place.
    ///
    /// ```
    /// # use tutti_midi_file::{LeadTrack, Layout, SmfDivision, StandardMidiFile, Track};
    /// let file = StandardMidiFile::new(SmfDivision::per_quarter(480), Layout::Format0(LeadTrack::new(Track::new())))?;
    /// let mut bytes = Vec::new();
    /// file.write(&mut bytes)?;
    /// assert_eq!(StandardMidiFile::from_bytes(&bytes)?, file);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`WriteError::Writer`] if the writer fails.
    pub fn write(&self, dst: impl std::io::Write) -> Result<(), WriteError> {
        write_bytes(&self.encode(), dst)
    }

    /// The SMF format word.
    #[must_use]
    pub fn format(&self) -> SmfFormat {
        self.format
    }

    /// The division word.
    #[must_use]
    pub fn division(&self) -> SmfDivision {
        self.division
    }

    /// The file's time, as what its ticks count and whether its tracks share
    /// one timeline; each view answers only what its case has.
    pub fn timebase(&self) -> Timebase<'_> {
        let shared = self.format.shares_timeline();
        match self.division {
            SmfDivision::Metrical(ticks) if shared => Timebase::Metrical(MetricalView {
                file: self,
                ticks_per_quarter: ticks.into(),
            }),
            SmfDivision::Metrical(ticks) => Timebase::MetricalSequences(MetricalSequences {
                file: self,
                ticks_per_quarter: ticks.into(),
            }),
            SmfDivision::Smpte {
                fps,
                ticks_per_frame,
            } if shared => Timebase::Smpte(SmpteView {
                file: self,
                fps: fps.into(),
                ticks_per_frame,
            }),
            SmfDivision::Smpte {
                fps,
                ticks_per_frame,
            } => Timebase::SmpteSequences(SmpteSequences {
                file: self,
                fps: fps.into(),
                ticks_per_frame,
            }),
        }
    }

    /// The tracks, as the file has them.
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The [`Lead`]s of each track, as the writer puts them first.
    pub(crate) fn leads(&self) -> Vec<Vec<Lead>> {
        leads(&self.tracks, &self.openings, self.copyright.as_deref())
    }

    /// What reading this file changed to make it writable, in the order of
    /// the tracks: empty for a file built with [`new`](Self::new) and for one
    /// whose bytes already keep the rules.
    ///
    /// SMF 1.0 binds what a file holds, not what a reader does with one that
    /// does not. Section 3.3: "Sequence Number and Sequence/Track Name events,
    /// if present, must appear at time 0"; the Sequence Number "must occur at
    /// the beginning of a track, before any nonzero delta-times, and before
    /// any transmittable MIDI events" and, "in a format 0 or 1 MIDI file, ...
    /// this number should be contained in the first (or only) track"; the
    /// SMPTE Offset "should be present at the beginning of the track" under
    /// the same words and "in a format 1 file, ... must be stored with the
    /// tempo map, and has no meaning in any of the other tracks"; the
    /// copyright notice "should be the first event in the first track chunk,
    /// at time 0". Section 3: "A syntactic system exclusive message must
    /// always end with an F7" and "there also must not be any transmittable
    /// MIDI events in between the packets of a multi-packet system exclusive
    /// message". None says what a program does with a file that breaks them,
    /// so a reader accepts the file, makes it writable, and records each change
    /// here. Section 2.2 asks every file to specify its tempo and time
    /// signature ("All MIDI Files should specify tempo and time signature. If
    /// they don't, the time signature is assumed to be 4/4, and the tempo 120
    /// beats per minute"), so a read adds the ones that no track of a format 0 or
    /// 1 file, or that a format 2 pattern (or a track of a format above 2),
    /// lacks at tick 0 ([`ReadRepair::DefaultTempo`],
    /// [`ReadRepair::DefaultTimeSignature`]), in an SMPTE division too, where
    /// they are inert.
    #[must_use]
    pub fn repairs(&self) -> &[ReadRepair] {
        &self.repairs
    }

    /// The file's copyright notice as the file stores it (no encoding is
    /// declared), if it has one: the first event of the first track (SMF 1.0
    /// section 3.3).
    #[must_use]
    pub fn copyright(&self) -> Option<&[u8]> {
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

    /// Where the tracks of a file of one timeline end: the longest track's end
    /// (an SMF's End of Track), at least where the last event lands.
    pub(super) fn shared_end(&self) -> Tick {
        self.tracks.iter().map(Track::end).max().unwrap_or_default()
    }

    /// The events of every track merged by tick (a file of one timeline).
    pub(super) fn merged(&self) -> Vec<(Tick, &SmfEvent)> {
        let mut all: Vec<(Tick, &SmfEvent)> = self
            .tracks
            .iter()
            .flat_map(|t| t.events().iter().map(|(tick, event)| (*tick, event)))
            .collect();
        // Stable: equal ticks keep track order, then the track's own.
        all.sort_by_key(|&(tick, _)| tick);
        all
    }
}
