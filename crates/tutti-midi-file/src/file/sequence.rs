use std::sync::Arc;

use tutti_music::{MeterMap, SmpteFrameRate};
use tutti_tempo::{TempoError, TempoMap};
use tutti_units::{Beat, Seconds};

#[cfg(doc)]
use super::Timebase;
use super::{
    RefusedTimeSignature, SmfEvent, SmfTimeline, StandardMidiFile, Tick, Track, meter_of,
    stated_of, tempo_map,
};
use crate::{SmfDivision, SmfFrameRate, SmfTicksPerFrame, SmfTicksPerQuarter};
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

/// A timeline's clock: what its ticks count, and what that gives. A tick is
/// either a fraction of a quarter note or a fraction of a second, so what a
/// timeline derives from its events differs by kind: a metrical one has a tempo
/// map and a meter, an SMPTE one has neither.
#[derive(Clone, Debug)]
pub(crate) enum Timing {
    Metrical(Metrical),
    Smpte(Smpte),
}

impl Timing {
    /// The timing of the timeline of `tracks` in `division`.
    pub(crate) fn of(division: SmfDivision, tracks: &[Track]) -> Result<Self, TempoError> {
        Ok(match division {
            SmfDivision::Metrical(ticks) => {
                let tempo_map = tempo_map(ticks.into(), tracks)?;
                let beats = merged(tracks)
                    .into_iter()
                    .map(|(tick, event)| (tick.beats(ticks.into()), event));
                let (meter, refused) = meter_of(stated_of(beats));
                Self::Metrical(Metrical {
                    ticks,
                    tempo_map,
                    meter,
                    refused,
                })
            }
            SmfDivision::Smpte {
                fps,
                ticks_per_frame,
            } => Self::Smpte(Smpte {
                fps,
                ticks_per_frame,
            }),
        })
    }

    pub(super) fn clock(&self) -> Clock<'_> {
        match self {
            Self::Metrical(metrical) => Clock::Metrical(metrical),
            Self::Smpte(smpte) => Clock::Smpte(smpte),
        }
    }
}

/// A file's timing by timeline: one for the tracks of a format 0 or 1 file, which
/// share one, and one per track otherwise.
#[derive(Clone, Debug)]
pub(crate) enum Timings {
    Shared(Timing),
    PerTrack(Vec<Timing>),
}

/// What a timeline's ticks count (SMF 1.0 section 2.1, the division) and what
/// follows from it ([`Sequence::clock`]).
#[derive(Clone, Copy, Debug)]
pub enum Clock<'a> {
    /// Ticks are fractions of a quarter note: a beat grid, a tempo map and a
    /// meter.
    Metrical(&'a Metrical),
    /// Ticks are fractions of a second: no beat grid of its own.
    Smpte(&'a Smpte),
}

impl Clock<'_> {
    /// The division word's content.
    #[must_use]
    pub fn division(self) -> SmfDivision {
        match self {
            Self::Metrical(metrical) => SmfDivision::Metrical(metrical.ticks),
            Self::Smpte(smpte) => SmfDivision::Smpte {
                fps: smpte.fps,
                ticks_per_frame: smpte.ticks_per_frame,
            },
        }
    }

    /// Seconds from the start to `tick`: [`Metrical::seconds_at`] or
    /// [`Smpte::seconds_at`].
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        match self {
            Self::Metrical(metrical) => metrical.seconds_at(tick),
            Self::Smpte(smpte) => smpte.seconds_at(tick),
        }
    }
}

/// The clock of a metrical timeline (SMF 1.0 section 2.1: ticks per quarter
/// note), with the tempo map and meter its events declare, derived once when
/// the file is built.
#[derive(Clone, Debug)]
pub struct Metrical {
    ticks: SmfTicksPerQuarter,
    tempo_map: Arc<TempoMap>,
    meter: MeterMap,
    refused: Vec<RefusedTimeSignature>,
}

impl Metrical {
    /// The division as ticks per quarter note.
    #[must_use]
    pub fn ticks_per_quarter(&self) -> SmfTicksPerQuarter {
        self.ticks
    }

    /// `tick` in quarter notes: the tick over the division.
    #[must_use]
    pub fn beat_at(&self, tick: Tick) -> Beat {
        tick.beats(self.ticks.into())
    }

    /// Seconds from the start to `tick`, over the [`tempo_map`](Self::tempo_map):
    /// each stretch between two changes at its own tempo (a file's changes are
    /// all steps). What an offline render of the file lasts is `seconds_at`
    /// of its end.
    #[must_use]
    pub fn seconds_at(&self, tick: Tick) -> Seconds {
        self.tempo_map.seconds_at(self.beat_at(tick))
    }

    /// The tempo map, built from the Set Tempo meta events across the
    /// timeline's tracks, steps at the tick each lands on. A timeline that sets
    /// none at the start plays at 120 BPM until the first, the MIDI default.
    /// Two at one tick: the later governs, as a sequencer applying them in
    /// order would. The map is derived from the events and never set apart
    /// from them: a Set Tempo stays an event of its track, so a write gives
    /// back the exact event, and a zero (no valid tempo) is kept but makes no
    /// step.
    ///
    /// The map is the file's data. Reading or loading the file leaves a
    /// session's tempo as it was: a project adopts the map only through an
    /// explicit call of its own. It is shared: `metrical.tempo_map().clone()`
    /// is a reference count.
    #[must_use]
    pub fn tempo_map(&self) -> &Arc<TempoMap> {
        &self.tempo_map
    }

    /// The meter: a change at the beat each Time Signature meta event lands on
    /// (a change that falls mid-bar makes the bar before it short), 4/4 from
    /// beat 0 where the timeline declares none there. A Time Signature no
    /// [`TimeSignature`] holds is not a change:
    /// [`refused_time_signatures`](Self::refused_time_signatures) lists it.
    ///
    /// Like the tempo map, the meter is the file's data and a project adopts
    /// it only through an explicit call of its own.
    #[must_use]
    pub fn meter_map(&self) -> &MeterMap {
        &self.meter
    }

    /// The Time Signature events that [`meter_map`](Self::meter_map) leaves
    /// out, in order.
    #[must_use]
    pub fn refused_time_signatures(&self) -> &[RefusedTimeSignature] {
        &self.refused
    }
}

/// The clock of an SMPTE timeline (SMF 1.0 section 2.1: a frame rate and ticks
/// per frame): a tick is a fixed fraction of a second. Its Set Tempo and Time
/// Signature events place nothing, so it has no tempo map or meter.
#[derive(Clone, Copy, Debug)]
pub struct Smpte {
    fps: SmfFrameRate,
    ticks_per_frame: SmfTicksPerFrame,
}

impl Smpte {
    /// Frames per second.
    #[must_use]
    pub fn fps(self) -> SmpteFrameRate {
        self.fps.into()
    }

    /// The resolution within a frame.
    #[must_use]
    pub fn ticks_per_frame(self) -> SmfTicksPerFrame {
        self.ticks_per_frame
    }

    /// Seconds from the start to `tick`: the tick over the ticks in a second,
    /// `fps * ticks per frame`, with 29.97 as 30000/1001 (the specification
    /// says "-29 corresponds to 30 drop frame").
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        let (frames, per) = self.fps().ratio();
        let ticks = frames * u64::from(self.ticks_per_frame.get());
        Seconds::new(tick.0 as f64 * per as f64 / ticks as f64)
    }
}

/// One timeline of a [`StandardMidiFile`]: a [`Clock`] (what its ticks count)
/// and the tracks that play on it. A format 0 or 1 file is one sequence over
/// all its tracks ([`Timebase::Shared`]); a file of independent sequences has
/// one per track ([`Timebase::Sequences`]).
#[derive(Clone, Copy, Debug)]
pub struct Sequence<'a> {
    pub(super) clock: Clock<'a>,
    pub(super) tracks: &'a [Track],
    pub(super) number: u16,
}

impl<'a> Sequence<'a> {
    /// What the sequence's ticks count. A metrical clock has the beat grid,
    /// the tempo map and the meter; an SMPTE clock has the rate.
    #[must_use]
    pub fn clock(self) -> Clock<'a> {
        self.clock
    }

    /// The division: ticks per quarter note, or an SMPTE frame rate and ticks
    /// per frame ([`Clock::division`]).
    #[must_use]
    pub fn division(self) -> SmfDivision {
        self.clock.division()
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

    /// Seconds from the start of the sequence to `tick` ([`Clock::seconds_at`]).
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        self.clock.seconds_at(tick)
    }

    /// Every event of the sequence as `(seconds, event)`, in order: the tracks
    /// merged by tick, ties in track order and then in the track's own order.
    pub fn events_in_seconds(self) -> impl Iterator<Item = (Seconds, &'a SmfEvent)> {
        merged(self.tracks)
            .into_iter()
            .map(move |(tick, event)| (self.seconds_at(tick), event))
    }

    /// Every event of the sequence as `(beat, event)`, in
    /// [`events_in_seconds`](Self::events_in_seconds)' order. A metrical tick is
    /// its fraction of a quarter note and `tempo` is not read; an SMPTE tick is
    /// at its seconds, which `tempo` places on a beat.
    pub fn events<'t>(
        self,
        tempo: &'t TempoMap,
    ) -> impl Iterator<Item = (Beat, &'a SmfEvent)> + use<'a, 't> {
        merged(self.tracks)
            .into_iter()
            .map(move |(tick, event)| (self.beat_over(tick, tempo), event))
    }

    /// `tick` in quarter notes over `tempo`, as [`events`](Self::events) places it.
    fn beat_over(self, tick: Tick, tempo: &TempoMap) -> Beat {
        match self.clock {
            Clock::Metrical(metrical) => metrical.beat_at(tick),
            Clock::Smpte(smpte) => tempo.beat_at_seconds(smpte.seconds_at(tick)),
        }
    }

    /// The sequence as the packets a clip plays, `(Beat, Ump)` in
    /// [`events`](Self::events)' order, placed over `tempo` as it does. Every
    /// beat is finite.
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
    /// - [`Meta`](SmfEvent::Meta) events are not messages: the tempo is a
    ///   metrical clock's [`tempo_map`](Metrical::tempo_map), and the rest
    ///   (text, time and key signature, ...) are not on the timeline.
    ///
    /// What has no packet is in [`SmfTimeline::dropped`] with its
    /// [`TimelineDrop`](crate::TimelineDrop), not lost silently: a bare `F7`
    /// escape (the arbitrary bytes SMF 1.0 section 3.2 allows, which no packet
    /// holds), a divided message left unfinished, and one with a byte of 128
    /// or more.
    ///
    /// ```
    /// use tutti_midi_file::{Clock, LeadTrack, Layout, SmfDivision, StandardMidiFile, Tick, Timebase, Track};
    /// use tutti_units::Beat;
    /// use tutti_ump::{MidiChannel, NoteNumber, U7};
    ///
    /// let track = Track::new().note(Tick(480), Tick(960), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// let file = StandardMidiFile::new(SmfDivision::per_quarter(480), Layout::Format0(LeadTrack::new(track)))?;
    /// let Timebase::Shared(shared) = file.timebase() else { panic!("one timeline") };
    /// let sequence = shared.sequence();
    /// let Clock::Metrical(metrical) = sequence.clock() else { panic!("metrical time") };
    /// let clip = sequence.timeline(metrical.tempo_map());
    /// assert_eq!(clip.packets.len(), 2);
    /// assert_eq!(clip.packets[0].0, Beat::new(1.0));
    /// assert_eq!(clip.packets[1].0, Beat::new(2.0));
    /// assert!(clip.dropped.is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn timeline(self, tempo: &TempoMap) -> SmfTimeline {
        SmfTimeline::of(self.events(tempo))
    }

    /// Each track as the packets a clip plays, in track order, placed over
    /// `tempo` as [`events`](Self::events) does. The rule is
    /// [`timeline`](Self::timeline)'s.
    pub fn timelines<'t>(
        self,
        tempo: &'t TempoMap,
    ) -> impl ExactSizeIterator<Item = SmfTimeline> + use<'a, 't> {
        self.tracks
            .iter()
            .map(move |track| track.timeline_by(|tick| self.beat_over(tick, tempo)))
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
