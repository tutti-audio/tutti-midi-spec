use std::sync::Arc;

use tutti_music::MeterMap;
use tutti_tempo::{TempoError, TempoMap};
use tutti_units::{Beat, Seconds};

#[cfg(doc)]
use super::Timebase;
use super::defaults::DEFAULT_TEMPO;
use super::{
    RefusedTimeSignature, SmfEvent, SmfTimeline, StandardMidiFile, Tick, Track, meter_of,
    stated_of, tempo_map,
};
use crate::SmfDivision;
#[cfg(doc)]
use tutti_music::TimeSignature;

/// The events of `tracks` merged by tick: ties in track order, then in the
/// track's own.
fn merged(tracks: &[Track]) -> Vec<(Tick, &SmfEvent)> {
    let mut all: Vec<(Tick, &SmfEvent)> = tracks
        .iter()
        .flat_map(|t| t.events().iter().map(|(tick, event)| (*tick, event)))
        .collect();
    // Stable: equal ticks keep track order, then the track's own.
    all.sort_by_key(|&(tick, _)| tick);
    all
}

/// What a timeline's events derive, once when the file is built: its tempo map
/// and its meter.
#[derive(Clone, Debug)]
pub(crate) struct Timing {
    tempo_map: Arc<TempoMap>,
    meter: MeterMap,
    refused: Vec<RefusedTimeSignature>,
}

impl Timing {
    /// The timing of the timeline of `tracks` in `division`. The tempo map is
    /// the Set Tempo events' as steps; an SMPTE division counts its ticks in
    /// seconds, so its Set Tempo events place no tick and its map is the
    /// 120 BPM default, which puts the meter on beats.
    pub(crate) fn of(division: SmfDivision, tracks: &[Track]) -> Result<Self, TempoError> {
        let tempo_map = match division {
            SmfDivision::Metrical(ticks) => tempo_map(ticks.into(), tracks)?,
            SmfDivision::Smpte { .. } => Arc::new(TempoMap::constant(DEFAULT_TEMPO)),
        };
        let beats = merged(tracks)
            .into_iter()
            .map(|(tick, event)| (division.beat_at(tick, &tempo_map), event));
        let (meter, refused) = meter_of(stated_of(beats));
        Ok(Self {
            tempo_map,
            meter,
            refused,
        })
    }
}

/// A file's timing by timeline: one for the tracks of a format 0 or 1 file, which
/// share one, and one per track otherwise.
#[derive(Clone, Debug)]
pub(crate) enum Timings {
    Shared(Timing),
    PerTrack(Vec<Timing>),
}

/// One timeline of a [`StandardMidiFile`]: a division (what its ticks count),
/// the tracks that play on it and the tempo map and meter their events
/// declare. A format 0 or 1 file is one sequence over all its tracks
/// ([`Timebase::Shared`]); a file of independent sequences has one per track
/// ([`Timebase::Sequences`]).
#[derive(Clone, Copy, Debug)]
pub struct Sequence<'a> {
    pub(super) division: SmfDivision,
    pub(super) tracks: &'a [Track],
    pub(super) timing: &'a Timing,
    pub(super) number: u16,
}

impl<'a> Sequence<'a> {
    /// The division: ticks per quarter note, or an SMPTE frame rate and ticks
    /// per frame.
    #[must_use]
    pub fn division(self) -> SmfDivision {
        self.division
    }

    /// The sequence's number: its Sequence Number event's, or its place in
    /// the file when it has none. The specification says the sequences'
    /// locations in order are the default and names no base; tutti counts
    /// from 0. An explicit number equal to another sequence's number or place
    /// is not refused: the specification does not call numbers unique, and
    /// each sequence reports its own. Of a file of one timeline it is the
    /// first track's.
    #[must_use]
    pub fn number(self) -> u16 {
        self.number
    }

    /// The tracks of the sequence: all of a file of one timeline, the one
    /// track of an independent sequence.
    #[must_use]
    pub fn tracks(self) -> &'a [Track] {
        self.tracks
    }

    /// Where the sequence ends: its longest track's end (an SMF's End of
    /// Track), at least where the last event lands.
    #[must_use]
    pub fn end(self) -> Tick {
        self.tracks.iter().map(Track::end).max().unwrap_or_default()
    }

    /// The tempo map of the sequence, built from the Set Tempo meta events
    /// across its tracks, steps at the tick each lands on. A sequence that
    /// sets none at the start plays at 120 BPM until the first, the MIDI
    /// default. Two at one tick: the later governs, as a sequencer applying
    /// them in order would. The map is derived from the events and never set
    /// apart from them: a Set Tempo stays an event of its track, so a write
    /// gives back the exact event, and a zero (no valid tempo) is kept but
    /// makes no step.
    ///
    /// A sequence in SMPTE time ([`SmfDivision::Smpte`]) counts its ticks in
    /// seconds, so its Set Tempo events place nothing and its map is the
    /// 120 BPM default; [`timelines`](Self::timelines) takes another map.
    ///
    /// The map is the file's data. Reading or loading the file leaves a
    /// session's tempo as it was: a project adopts the map only through an
    /// explicit call of its own. It is shared: `sequence.tempo_map().clone()`
    /// is a reference count.
    #[must_use]
    pub fn tempo_map(self) -> &'a Arc<TempoMap> {
        &self.timing.tempo_map
    }

    /// The meter of the sequence: a change at the beat each Time Signature
    /// meta event lands on (a change that falls mid-bar makes the bar before
    /// it short), 4/4 from beat 0 where the sequence declares none there. A
    /// Time Signature no [`TimeSignature`] holds is not a change:
    /// [`refused_time_signatures`](Self::refused_time_signatures) lists it.
    ///
    /// Like the tempo map, the meter is the file's data and a project adopts
    /// it only through an explicit call of its own.
    #[must_use]
    pub fn meter_map(self) -> &'a MeterMap {
        &self.timing.meter
    }

    /// The Time Signature events of the sequence that
    /// [`meter_map`](Self::meter_map) leaves out, in order.
    #[must_use]
    pub fn refused_time_signatures(self) -> &'a [RefusedTimeSignature] {
        &self.timing.refused
    }

    /// `tick` in quarter notes over the sequence's tempo map
    /// ([`SmfDivision::beat_at`]).
    #[must_use]
    pub fn beat_at(self, tick: Tick) -> Beat {
        self.division.beat_at(tick, &self.timing.tempo_map)
    }

    /// Seconds from the start of the sequence to `tick`, over its
    /// [`tempo_map`](Self::tempo_map) ([`SmfDivision::seconds_at`]): each
    /// stretch between two changes at its own tempo (a file's changes are all
    /// steps).
    ///
    /// What an offline render of a metrical file lasts is
    /// `seconds_at(sequence.end())`.
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        self.division.seconds_at(tick, &self.timing.tempo_map)
    }

    /// Every event of the sequence as `(beat, event)`, in order: the tracks
    /// merged by tick, ties in track order and then in the track's own order.
    pub fn events(self) -> impl Iterator<Item = (Beat, &'a SmfEvent)> {
        merged(self.tracks)
            .into_iter()
            .map(move |(tick, event)| (self.beat_at(tick), event))
    }

    /// Every event of the sequence as `(seconds, event)`, in
    /// [`events`](Self::events)' order.
    pub fn events_in_seconds(self) -> impl Iterator<Item = (Seconds, &'a SmfEvent)> {
        merged(self.tracks)
            .into_iter()
            .map(move |(tick, event)| (self.seconds_at(tick), event))
    }

    /// The sequence as the packets a clip plays, `(Beat, Ump)` in
    /// [`events`](Self::events)' order. Every beat is finite.
    ///
    /// The rule, one event at a time:
    ///
    /// - A [`Channel`](SmfEvent::Channel) message passes as its MIDI 1.0
    ///   packet on the first Group.
    /// - A [`SysEx`](SmfEvent::SysEx) ending in `F7` goes out as its SysEx7
    ///   packets (M2-104 section 7.7), all at the event's beat.
    /// - A divided message (SMF 1.0 section 3.2: an `F0` event not ending in
    ///   `F7` starts it, the [`Escape`](SmfEvent::Escape) events after it
    ///   continue it, and the one ending in `F7` ends it) goes out as a SysEx7
    ///   Start, Continues and an End, each packet at the beat of the event its
    ///   bytes are in, six bytes to a packet at most: the pauses between its
    ///   parts stay. No transmittable event goes between its parts (SMF 1.0
    ///   section 3.2), so one that does ends it unfinished, as does the next
    ///   `F0` event or the end of the file.
    /// - [`Meta`](SmfEvent::Meta) events are not messages: the tempo is the
    ///   sequence's [`tempo_map`](Self::tempo_map), and the rest (text, time
    ///   and key signature, ...) are not on the timeline.
    ///
    /// What has no packet is in [`SmfTimeline::dropped`] with its
    /// [`TimelineDrop`](crate::TimelineDrop), not lost silently: a bare `F7`
    /// escape (the arbitrary bytes SMF 1.0 section 3.2 allows, which no packet
    /// holds), a divided message left unfinished, and one with a byte of 128
    /// or more.
    ///
    /// ```
    /// use tutti_midi_file::{LeadTrack, Layout, SmfDivision, StandardMidiFile, Tick, Timebase, Track};
    /// use tutti_units::Beat;
    /// use tutti_ump::{MidiChannel, NoteNumber, U7};
    ///
    /// let track = Track::new().note(Tick(480), Tick(960), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// let file = StandardMidiFile::new(SmfDivision::per_quarter(480), Layout::Format0(LeadTrack::new(track)))?;
    /// let Timebase::Shared(shared) = file.timebase() else { panic!("one timeline") };
    /// let clip = shared.sequence().timeline();
    /// assert_eq!(clip.packets.len(), 2);
    /// assert_eq!(clip.packets[0].0, Beat::new(1.0));
    /// assert_eq!(clip.packets[1].0, Beat::new(2.0));
    /// assert!(clip.dropped.is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn timeline(self) -> SmfTimeline {
        SmfTimeline::of(self.events())
    }

    /// Each track as the packets a clip plays, in track order, placed in beats
    /// over `tempo` ([`SmfDivision::beat_at`]): an SMPTE event at `s` seconds
    /// lands on `tempo.beat_at_seconds(s)`, so a Set Tempo of the file moves
    /// nothing and the map alone sets the beats. The rule is
    /// [`timeline`](Self::timeline)'s.
    pub fn timelines<'t>(
        self,
        tempo: &'t TempoMap,
    ) -> impl ExactSizeIterator<Item = SmfTimeline> + use<'a, 't> {
        self.tracks
            .iter()
            .map(move |track| track.timeline_by(|tick| self.division.beat_at(tick, tempo)))
    }
}

/// The sequence of a [`StandardMidiFile`] of format 0 or 1, whose tracks share
/// one timeline ([`Timebase::Shared`]): the clip it converts to as well as
/// what its [`Sequence`] reads.
#[derive(Clone, Copy, Debug)]
pub struct Shared<'a> {
    pub(super) file: &'a StandardMidiFile,
    pub(super) sequence: Sequence<'a>,
}

impl<'a> Shared<'a> {
    /// The timeline, over all the file's tracks.
    #[must_use]
    pub fn sequence(self) -> Sequence<'a> {
        self.sequence
    }
}
