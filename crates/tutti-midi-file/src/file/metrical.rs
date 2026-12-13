use std::sync::Arc;

use tutti_music::MeterMap;
use tutti_tempo::TempoMap;
use tutti_ump::TicksPerQuarterNote;
use tutti_units::{Beat, Seconds};

use super::{
    RefusedTimeSignature, SmfEvent, SmfTimeline, StandardMidiFile, Tick, Track, meter_of, stated_of,
};
#[cfg(doc)]
use super::{Timebase, TimelineDrop};
#[cfg(doc)]
use tutti_music::TimeSignature;

/// A [`StandardMidiFile`] whose ticks are quarter notes and whose tracks share one
/// timeline ([`Timebase::Metrical`]): the beat grid, the tempo map its Set
/// Tempo events declare, and the clip it converts to.
#[derive(Clone, Copy, Debug)]
pub struct MetricalView<'a> {
    pub(super) file: &'a StandardMidiFile,
    pub(super) ticks_per_quarter: TicksPerQuarterNote,
}

impl<'a> MetricalView<'a> {
    /// The division as ticks per quarter note.
    #[must_use]
    pub fn ticks_per_quarter(self) -> TicksPerQuarterNote {
        self.ticks_per_quarter
    }

    /// `tick` in quarter notes: the tick over the division.
    #[must_use]
    pub fn beat_at(self, tick: Tick) -> Beat {
        tick.beats(self.ticks_per_quarter)
    }

    /// The tick nearest `beat`: the inverse of [`beat_at`](Self::beat_at),
    /// over the division alone (tempo does not enter). Rounds as
    /// [`Tick::from_beat`] does: halfway goes to the later tick, and `None` is
    /// a beat before 0 or past the last tick.
    #[must_use]
    pub fn tick_at(self, beat: Beat) -> Option<Tick> {
        Tick::from_beat(beat, self.ticks_per_quarter)
    }

    /// Where the file ends: its longest track's end (an SMF's End of Track), at
    /// least where the last event lands.
    #[must_use]
    pub fn end(self) -> Tick {
        self.file.shared_end()
    }

    /// The tempo map of the file's timeline, built from its Set Tempo meta
    /// events across all tracks, steps at the tick each lands on. A file that
    /// sets none at the start plays at 120 BPM until the first, the MIDI
    /// default. Two at one tick: the later governs, as a sequencer applying
    /// them in order would. The map is derived from the events and never set
    /// apart from them: a Set Tempo stays an event of its track, so a write
    /// gives back the exact event, and a zero (no valid tempo) is kept but
    /// makes no step.
    ///
    /// The map is the file's data. Reading or loading the file leaves a
    /// session's tempo as it was: a project adopts the map only through an
    /// explicit call of its own. It is shared: `file.tempo_map().clone()` is
    /// a reference count.
    #[must_use]
    pub fn tempo_map(self) -> &'a Arc<TempoMap> {
        // A file of one timeline always has exactly one tempo map (the
        // constructor builds one for it).
        &self.file.tempo_maps[0]
    }

    /// The meter of the file's timeline: a change at the beat each Time
    /// Signature meta event lands on (a change that falls mid-bar makes the bar
    /// before it short), 4/4 from beat 0 where the file declares none there.
    /// A Time Signature no [`TimeSignature`] holds is not a change:
    /// [`refused_time_signatures`](Self::refused_time_signatures) lists it.
    ///
    /// Like the tempo map, the meter is the file's data and a project adopts
    /// it only through an explicit call of its own.
    #[must_use]
    pub fn meter_map(self) -> MeterMap {
        meter_of(stated_of(self.events())).0
    }

    /// The Time Signature events of the timeline that
    /// [`meter_map`](Self::meter_map) leaves out, in order.
    #[must_use]
    pub fn refused_time_signatures(self) -> Vec<RefusedTimeSignature> {
        meter_of(stated_of(self.events())).1
    }

    /// Seconds from the start of the file to `tick`, over its
    /// [`tempo_map`](Self::tempo_map): each stretch between two changes at
    /// its own tempo (a file's changes are all steps).
    ///
    /// What an offline render of the file lasts is `seconds_at(view.end())`.
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        self.tempo_map().seconds_at(self.beat_at(tick))
    }

    /// Every event of the file's one timeline as `(beat, event)`, in order:
    /// the tracks merged by tick, ties in track order and then in the track's
    /// own order.
    pub fn events(self) -> impl Iterator<Item = (Beat, &'a SmfEvent)> {
        let tpq = self.ticks_per_quarter;
        self.file
            .merged()
            .into_iter()
            .map(move |(tick, event)| (tick.beats(tpq), event))
    }

    /// The file's one timeline as the packets a clip plays, `(Beat, Ump)` in
    /// order ([`events`](Self::events)' order). Every beat is finite.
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
    ///   file's [`tempo_map`](Self::tempo_map), and the rest (text, time and
    ///   key signature, ...) are not on the timeline.
    ///
    /// What has no packet is in [`SmfTimeline::dropped`] with its
    /// [`TimelineDrop`], not lost silently: a bare `F7` escape (the arbitrary
    /// bytes SMF 1.0 section 3.2 allows, which no packet holds), a divided
    /// message left unfinished, and one with a byte of 128 or more.
    ///
    /// ```
    /// use tutti_midi_file::{LeadTrack, Layout, SmfDivision, StandardMidiFile, Tick, Track};
    /// use tutti_units::Beat;
    /// use tutti_ump::{MidiChannel, NoteNumber, U7};
    ///
    /// let track = Track::new().note(Tick(480), Tick(960), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// let file = StandardMidiFile::new(SmfDivision::per_quarter(480), Layout::Format0(LeadTrack::new(track)))?;
    /// let clip = file.timebase().metrical().unwrap().timeline();
    /// assert_eq!(clip.packets.len(), 2);
    /// assert_eq!(clip.packets[0].0, Beat::new(1.0));
    /// assert_eq!(clip.packets[1].0, Beat::new(2.0));
    /// assert!(clip.dropped.is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn timeline(self) -> SmfTimeline {
        SmfTimeline::of(self.events())
    }
}

/// A [`StandardMidiFile`] of independent sequences whose ticks are quarter notes
/// ([`Timebase::MetricalSequences`]): each track is a sequence with its own
/// tempo map, and there is no one timeline to merge, convert to a clip or
/// read a time on.
#[derive(Clone, Copy, Debug)]
pub struct MetricalSequences<'a> {
    pub(super) file: &'a StandardMidiFile,
    pub(super) ticks_per_quarter: TicksPerQuarterNote,
}

impl<'a> MetricalSequences<'a> {
    /// The division as ticks per quarter note.
    #[must_use]
    pub fn ticks_per_quarter(self) -> TicksPerQuarterNote {
        self.ticks_per_quarter
    }

    /// The sequences, one per track in track order.
    pub fn sequences(self) -> impl ExactSizeIterator<Item = MetricalSequence<'a>> {
        let Self {
            file,
            ticks_per_quarter,
        } = self;
        file.tracks.iter().zip(&file.tempo_maps).enumerate().map(
            move |(index, (track, tempo_map))| MetricalSequence {
                track,
                tempo_map,
                ticks_per_quarter,
                number: file.openings[index].number_at(index),
            },
        )
    }
}

/// One track of a [`MetricalSequences`] file, on its own beat grid and tempo
/// map.
#[derive(Clone, Copy, Debug)]
pub struct MetricalSequence<'a> {
    track: &'a Track,
    tempo_map: &'a Arc<TempoMap>,
    ticks_per_quarter: TicksPerQuarterNote,
    number: u16,
}

impl<'a> MetricalSequence<'a> {
    /// The sequence's number: its Sequence Number event's, or its place in
    /// the file when it has none. The specification says the sequences'
    /// locations in order are the default and names no base; tutti counts
    /// from 0. An explicit number equal to another sequence's number or place
    /// is not refused: the specification does not call numbers unique, and
    /// each sequence reports its own.
    #[must_use]
    pub fn number(self) -> u16 {
        self.number
    }

    /// The sequence's track.
    #[must_use]
    pub fn track(self) -> &'a Track {
        self.track
    }

    /// Where the sequence ends: its track's end.
    #[must_use]
    pub fn end(self) -> Tick {
        self.track.end()
    }

    /// The tempo map of this sequence, built from the Set Tempo events of its
    /// track alone (see [`MetricalView::tempo_map`] for the rule).
    ///
    /// It is shared: `sequence.tempo_map().clone()` is a reference count.
    #[must_use]
    pub fn tempo_map(self) -> &'a Arc<TempoMap> {
        self.tempo_map
    }

    /// The meter of the sequence's track: a change at the beat each Time
    /// Signature event lands on (a change that falls mid-bar makes the bar
    /// before it short), 4/4 from beat 0 where the file declares none there.
    /// A Time Signature no [`TimeSignature`] holds is not a change:
    /// [`refused_time_signatures`](Self::refused_time_signatures) lists it.
    #[must_use]
    pub fn meter_map(self) -> MeterMap {
        meter_of(stated_of(self.events())).0
    }

    /// The Time Signature events of the track that
    /// [`meter_map`](Self::meter_map) leaves out, in order.
    #[must_use]
    pub fn refused_time_signatures(self) -> Vec<RefusedTimeSignature> {
        meter_of(stated_of(self.events())).1
    }

    /// `tick` in quarter notes: the tick over the division.
    #[must_use]
    pub fn beat_at(self, tick: Tick) -> Beat {
        tick.beats(self.ticks_per_quarter)
    }

    /// Seconds from the start of the sequence to `tick`, over its
    /// [`tempo_map`](Self::tempo_map).
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        self.tempo_map.seconds_at(self.beat_at(tick))
    }

    /// The sequence's events as `(beat, event)`, in the track's order.
    pub fn events(self) -> impl Iterator<Item = (Beat, &'a SmfEvent)> {
        let tpq = self.ticks_per_quarter;
        self.track
            .events()
            .iter()
            .map(move |(tick, event)| (tick.beats(tpq), event))
    }
}
