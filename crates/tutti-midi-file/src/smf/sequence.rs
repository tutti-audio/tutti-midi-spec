use std::sync::Arc;

use tutti_music::{MeterMap, SmpteFrameRate};
use tutti_tempo::{TempoError, TempoMap};
use tutti_units::{Beat, Seconds};

use super::{Tick, meter_of, stated_of, tempo_map};
#[cfg(doc)]
use crate::Smf;
use crate::smf::header::{Division, FrameRate, TicksPerFrame, TicksPerQuarterNote};
use crate::smf::meta::InvalidTimeSignature;
use crate::smf::timeline::Timeline;
use crate::smf::track::{Event, Track};
#[cfg(doc)]
use tutti_music::TimeSignature;

/// The events of `tracks` merged by tick: ties in track order, then in the
/// track's own.
fn merged(tracks: &[Track]) -> Vec<(Tick, &Event)> {
    let mut all: Vec<(Tick, &Event)> = tracks
        .iter()
        .flat_map(|t| t.events().iter().map(|(tick, event)| (*tick, event)))
        .collect();
    // Stable: equal ticks keep track order, then the track's own.
    all.sort_by_key(|&(tick, _)| tick);
    all
}

/// How a sequence's ticks convert to time: as beats ([`Metrical`], with a tempo
/// map and a meter) or as seconds ([`Smpte`], with a frame rate).
///
/// Which one depends on the file's [`Division`] (SMF 1.0 section 2.1);
/// [`Sequence::clock`] returns it.
#[derive(Clone, Debug)]
pub enum Clock {
    /// Ticks are fractions of a quarter note: the sequence has a beat grid, a
    /// tempo map and a meter.
    Metrical(Metrical),
    /// Ticks are fractions of a second: the sequence has no beat grid of its
    /// own.
    Smpte(Smpte),
}

impl Clock {
    /// The clock of the timeline of `tracks` in `division`.
    pub(crate) fn new(division: Division, tracks: &[Track]) -> Result<Self, TempoError> {
        Ok(match division {
            Division::Metrical(ticks) => {
                let tempo_map = tempo_map(ticks.into(), tracks)?;
                let beats = merged(tracks)
                    .into_iter()
                    .map(|(tick, event)| (tick.to_beats(ticks.into()), event));
                let (meter, refused) = meter_of(stated_of(beats));
                Self::Metrical(Metrical {
                    ticks,
                    tempo_map,
                    meter,
                    refused,
                })
            }
            Division::Smpte {
                frames_per_second,
                ticks_per_frame,
            } => Self::Smpte(Smpte {
                frames_per_second,
                ticks_per_frame,
            }),
        })
    }

    /// Returns the [`Division`] this clock was made from.
    #[must_use]
    pub fn division(&self) -> Division {
        match self {
            Self::Metrical(metrical) => Division::Metrical(metrical.ticks),
            Self::Smpte(smpte) => Division::Smpte {
                frames_per_second: smpte.frames_per_second,
                ticks_per_frame: smpte.ticks_per_frame,
            },
        }
    }

    /// Returns the time in seconds from the start to `tick`; see
    /// [`Metrical::seconds_at`] and [`Smpte::seconds_at`].
    #[must_use]
    pub fn seconds_at(&self, tick: Tick) -> Seconds {
        match self {
            Self::Metrical(metrical) => metrical.seconds_at(tick),
            Self::Smpte(smpte) => smpte.seconds_at(tick),
        }
    }
}

/// The timing of a sequence whose ticks are fractions of a quarter note: the
/// tempo map and meter found in its events (SMF 1.0 section 2.1).
#[derive(Clone, Debug)]
pub struct Metrical {
    ticks: TicksPerQuarterNote,
    tempo_map: Arc<TempoMap>,
    meter: MeterMap,
    refused: Vec<InvalidTimeSignature>,
}

impl Metrical {
    /// Returns the number of ticks per quarter note.
    #[must_use]
    pub fn ticks_per_quarter_note(&self) -> TicksPerQuarterNote {
        self.ticks
    }

    /// Returns the position of `tick` in quarter notes (beats).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::Clock;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Beat;
    ///
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(Track::new())))?;
    /// let sequence = file.sequences().next().expect("a file has a sequence");
    /// let Clock::Metrical(metrical) = sequence.clock() else { panic!("metrical time") };
    /// assert_eq!(metrical.beat_at(Tick::new(720)), Beat::new(1.5));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn beat_at(&self, tick: Tick) -> Beat {
        tick.to_beats(self.ticks.into())
    }

    /// Returns the time in seconds from the start to `tick`, following the
    /// [`tempo_map`](Self::tempo_map), with each stretch between two tempo
    /// changes at its own tempo. The length of the whole file is
    /// `seconds_at` of its end.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::Clock;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Seconds;
    ///
    /// // With no Set Tempo the default is 120 BPM: a quarter note is half a second.
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(Track::new())))?;
    /// let sequence = file.sequences().next().expect("a file has a sequence");
    /// let Clock::Metrical(metrical) = sequence.clock() else { panic!("metrical time") };
    /// assert_eq!(metrical.seconds_at(Tick::new(960)), Seconds::new(1.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn seconds_at(&self, tick: Tick) -> Seconds {
        self.tempo_map.seconds_at(self.beat_at(tick))
    }

    /// Returns the tempo map made from the Set Tempo events of the sequence's
    /// tracks.
    ///
    /// It has 120 BPM until the first Set Tempo if the file does not set one at
    /// the start. If several Set Tempo events fall on one tick the last one
    /// counts, and a Set Tempo with value 0 stays in the file but does not
    /// change the map. The map describes the file: reading it changes nothing
    /// in your program, so apply it yourself where you need it. Cloning the
    /// returned `Arc` is cheap.
    #[must_use]
    pub fn tempo_map(&self) -> &Arc<TempoMap> {
        &self.tempo_map
    }

    /// Returns the meter, the bar lengths implied by the Time Signature events:
    /// 4/4 from the start unless the file sets another.
    ///
    /// A change in the middle of a bar shortens that bar. Time Signature events
    /// that cannot be represented as a [`TimeSignature`] are not included; see
    /// [`invalid_time_signatures`](Self::invalid_time_signatures).
    #[must_use]
    pub fn meter_map(&self) -> &MeterMap {
        &self.meter
    }

    /// Returns the Time Signature events that are not part of the
    /// [`meter_map`](Self::meter_map) because they cannot be represented, for
    /// example a numerator of 0.
    #[must_use]
    pub fn invalid_time_signatures(&self) -> &[InvalidTimeSignature] {
        &self.refused
    }
}

/// The timing of a sequence whose ticks are fixed fractions of a second: a frame
/// rate and a number of ticks per frame (SMF 1.0 section 2.1).
///
/// Its Set Tempo and Time Signature events place nothing, so it has no tempo
/// map or meter.
#[derive(Clone, Copy, Debug)]
pub struct Smpte {
    frames_per_second: FrameRate,
    ticks_per_frame: TicksPerFrame,
}

impl Smpte {
    /// Returns the frame rate.
    #[must_use]
    pub fn frames_per_second(self) -> SmpteFrameRate {
        self.frames_per_second.into()
    }

    /// Returns the number of ticks in a frame.
    #[must_use]
    pub fn ticks_per_frame(self) -> TicksPerFrame {
        self.ticks_per_frame
    }

    /// Returns the time in seconds from the start to `tick`.
    ///
    /// A second holds `frames_per_second * ticks per frame` ticks, with 29.97 frames per
    /// second being 30000/1001 (SMF 1.0 section 2.1: "-29 corresponds to 30
    /// drop frame").
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        let (frames, per) = self.frames_per_second().ratio();
        let ticks = frames * u64::from(self.ticks_per_frame.get());
        Seconds::new(tick.get() as f64 * per as f64 / ticks as f64)
    }
}

/// A group of tracks that share one timeline, borrowed from an [`Smf`].
///
/// A format 0 or 1 file has one sequence holding all its tracks; a format 2 file
/// has one per track ([`Smf::sequences`]). A sequence says what its ticks mean
/// ([`clock`](Self::clock)) and gives its events in time order.
///
/// SMF 1.0 section 2.1: a track chunk, or the tracks of a format 1 file, played as one timeline.
#[derive(Clone, Copy, Debug)]
pub struct Sequence<'a> {
    pub(super) clock: &'a Clock,
    pub(super) tracks: &'a [Track],
    pub(super) number: u16,
}

impl<'a> Sequence<'a> {
    /// Returns what the sequence's ticks mean: a metrical clock has the beat
    /// grid, the tempo map and the meter; an SMPTE clock has the frame rate.
    #[must_use]
    pub fn clock(self) -> &'a Clock {
        self.clock
    }

    /// Returns the [`Division`]: ticks per quarter note, or an SMPTE frame rate
    /// and ticks per frame.
    #[must_use]
    pub fn division(self) -> Division {
        self.clock.division()
    }

    /// Returns the sequence's number: the one its Sequence Number event gives,
    /// otherwise its position in the file counting from 0.
    ///
    /// Duplicate numbers are not rejected: the specification does not call
    /// numbers unique, and each sequence reports its own. For a file with one
    /// timeline it is the first track's.
    #[must_use]
    pub fn number(self) -> u16 {
        self.number
    }

    /// Returns the tracks of the sequence: all of them for a file with one
    /// timeline, the one track of an independent sequence.
    #[must_use]
    pub fn tracks(self) -> &'a [Track] {
        self.tracks
    }

    /// Returns the tick at which the sequence ends: the latest end of its
    /// tracks, or the last event if that is later.
    #[must_use]
    pub fn end_of_track(self) -> Tick {
        self.tracks
            .iter()
            .map(Track::end_of_track)
            .max()
            .unwrap_or_default()
    }

    /// Returns every event with its time in seconds, in time order.
    ///
    /// Events at the same tick come out in track order, then in order within
    /// their track.
    pub fn events_in_seconds(self) -> impl Iterator<Item = (Seconds, &'a Event)> {
        merged(self.tracks)
            .into_iter()
            .map(move |(tick, event)| (self.clock.seconds_at(tick), event))
    }

    /// Returns every event with its position in beats, in the order of
    /// [`events_in_seconds`](Self::events_in_seconds).
    ///
    /// For a metrical sequence `tempo` is not used. For an SMPTE sequence
    /// `tempo` converts the seconds to beats.
    pub fn events<'t>(
        self,
        tempo: &'t TempoMap,
    ) -> impl Iterator<Item = (Beat, &'a Event)> + use<'a, 't> {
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

    /// Returns the sequence as UMP packets with their positions in beats, in
    /// the order of [`events`](Self::events) and placed over `tempo` as it
    /// does. Every beat is a finite number.
    ///
    /// The rule, one event at a time:
    ///
    /// - A [`Midi`](Event::Midi) message passes as its MIDI 1.0
    ///   packet on the first Group.
    /// - A [`sysex::Event`](Event::SysEx) ending in `F7` goes out as its SysEx7
    ///   packets (M2-104 section 7.7), all at the event's beat.
    /// - A divided message (SMF 1.0 section 3.2: an `F0` event not ending in
    ///   `F7` starts it, the [`Escape`](crate::smf::sysex::Event::Escape) events after it
    ///   continue it, and the one ending in `F7` ends it) goes out as a SysEx7
    ///   Start, Continues and an End, each packet at the beat of the event its
    ///   bytes are in, six bytes to a packet at most: the pauses between its
    ///   parts stay. No transmittable event goes between its parts (SMF 1.0
    ///   section 3.2), so one that does ends it unfinished, as does the next
    ///   `F0` event or the end of the file.
    /// - [`meta::Event`](Event::Meta) events are not messages: the tempo is a
    ///   metrical clock's [`tempo_map`](Metrical::tempo_map), and the rest
    ///   (text, time and key signature, ...) are not on the timeline.
    ///
    /// What has no packet is listed in [`Timeline::dropped`] with its
    /// [`timeline::Dropped`](crate::smf::timeline::Dropped), not lost silently: a bare `F7`
    /// escape (the arbitrary bytes SMF 1.0 section 3.2 allows, which no packet
    /// holds), a divided message left unfinished, and one with a byte of 128
    /// or more.
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::Clock;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Beat;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let track = Track::new().note(Tick::new(480), Tick::new(960), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// let sequence = file.sequences().next().expect("a file has a sequence");
    /// let Clock::Metrical(metrical) = sequence.clock() else { panic!("metrical time") };
    /// let clip = sequence.timeline(metrical.tempo_map());
    /// assert_eq!(clip.packets.len(), 2);
    /// assert_eq!(clip.packets[0].0, Beat::new(1.0));
    /// assert_eq!(clip.packets[1].0, Beat::new(2.0));
    /// assert!(clip.dropped.is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn timeline(self, tempo: &TempoMap) -> Timeline {
        Timeline::new(self.events(tempo))
    }

    /// Returns the playable packets of each track separately, in track order,
    /// with beats computed over `tempo`. See [`timeline`](Self::timeline) for
    /// the rules.
    pub fn timelines<'t>(
        self,
        tempo: &'t TempoMap,
    ) -> impl ExactSizeIterator<Item = Timeline> + use<'a, 't> {
        self.tracks
            .iter()
            .map(move |track| track.timeline_by(|tick| self.beat_over(tick, tempo)))
    }
}
