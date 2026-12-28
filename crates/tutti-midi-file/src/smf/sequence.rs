use alloc::sync::Arc;
use alloc::vec::Vec;

use tutti_music::{MeterMap, SmpteFrameRate};
use tutti_tempo::{TempoError, TempoMap};
use tutti_units::{Beat, Seconds};

use super::defaults::DEFAULT_TEMPO;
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

/// What a sequence's ticks mean: beats or seconds.
///
/// It depends on the file's [`Division`] (SMF 1.0 section 2.1). [`Sequence::time`] returns it.
///
/// # Examples
///
/// Most files count in beats:
///
/// ```
/// use tutti_midi_file::smf::Time;
/// # use tutti_midi_file::{Smf, Tick};
/// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
/// # use tutti_midi_file::smf::track::Track;
/// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
/// # // One quarter note of middle C at 480 ticks per quarter note.
/// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
/// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
/// # let sequence = file.sequences().next().unwrap();
/// assert!(matches!(sequence.time(), Time::Metrical(_)));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub enum Time {
    /// Ticks are parts of a quarter note, so there are beats, a tempo and bars.
    Metrical(Metrical),
    /// Ticks are parts of a second, so there is no beat grid.
    Smpte(Smpte),
}

impl Time {
    /// The time of the timeline of `tracks` in `division`.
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

    /// Returns the [`Division`] this time was made from.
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
    /// # let sequence = file.sequences().next().unwrap();
    /// assert_eq!(sequence.time().division(), Division::per_quarter_note(480));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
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

    /// Returns the seconds from the start to `tick`.
    ///
    /// See [`Metrical::seconds_at`] and [`Smpte::seconds_at`].
    ///
    /// # Examples
    ///
    /// One quarter note at the default 120 beats per minute is half a second:
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// # let sequence = file.sequences().next().unwrap();
    /// assert_eq!(sequence.time().seconds_at(Tick::new(480)).get(), 0.5);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn seconds_at(&self, tick: Tick) -> Seconds {
        match self {
            Self::Metrical(metrical) => metrical.seconds_at(tick),
            Self::Smpte(smpte) => smpte.seconds_at(tick),
        }
    }
}

/// The timing of a sequence that counts in beats.
///
/// It holds the tempo map and the meter (the bar lengths) found in the sequence's events (SMF 1.0
/// section 2.1).
#[derive(Clone, Debug)]
pub struct Metrical {
    ticks: TicksPerQuarterNote,
    tempo_map: Arc<TempoMap>,
    meter: MeterMap,
    refused: Vec<InvalidTimeSignature>,
}

impl Metrical {
    /// Returns the number of ticks in a quarter note.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::smf::Time;
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// # let sequence = file.sequences().next().unwrap();
    /// # let Time::Metrical(metrical) = sequence.time() else { panic!() };
    /// assert_eq!(metrical.ticks_per_quarter_note().get(), 480);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn ticks_per_quarter_note(&self) -> TicksPerQuarterNote {
        self.ticks
    }

    /// Returns where `tick` falls, in quarter notes (beats).
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::Time;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Beat;
    ///
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(Track::new())))?;
    /// let sequence = file.sequences().next().expect("a file has a sequence");
    /// let Time::Metrical(metrical) = sequence.time() else { panic!("metrical time") };
    /// assert_eq!(metrical.beat_at(Tick::new(720)), Beat::new(1.5));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn beat_at(&self, tick: Tick) -> Beat {
        tick.to_beats(self.ticks.into())
    }

    /// Returns the seconds from the start to `tick`, following the tempo changes.
    ///
    /// Each stretch between two changes runs at its own [tempo](Self::tempo_map). The length of a
    /// file is `seconds_at` of its end.
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::Time;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Seconds;
    ///
    /// // With no Set Tempo the default is 120 BPM: a quarter note is half a second.
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(Track::new())))?;
    /// let sequence = file.sequences().next().expect("a file has a sequence");
    /// let Time::Metrical(metrical) = sequence.time() else { panic!("metrical time") };
    /// assert_eq!(metrical.seconds_at(Tick::new(960)), Seconds::new(1.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn seconds_at(&self, tick: Tick) -> Seconds {
        self.tempo_map.seconds_at(self.beat_at(tick))
    }

    /// Returns the tempo map: the tempo at each beat.
    ///
    /// It is made from the Set Tempo events. It is 120 beats per minute until the first one, if the
    /// file sets none at the start. Of several on one tick the last counts. A Set Tempo of 0 stays
    /// in the file but changes nothing here.
    ///
    /// Reading this changes nothing in your program: apply it where you need it. Cloning the
    /// returned `Arc` is cheap.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Beat;
    /// # use tutti_midi_file::smf::Time;
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// # let sequence = file.sequences().next().unwrap();
    /// # let Time::Metrical(metrical) = sequence.time() else { panic!() };
    /// assert_eq!(metrical.tempo_map().tempo_at(Beat::new(0.0)).get(), 120.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn tempo_map(&self) -> &Arc<TempoMap> {
        &self.tempo_map
    }

    /// Returns the meter: how many beats make a bar, from where.
    ///
    /// It is 4/4 from the start unless the file says otherwise. A change in the middle of a bar
    /// shortens that bar. Time signatures that cannot be used are left out; see
    /// [`invalid_time_signatures`](Self::invalid_time_signatures).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Beat;
    /// # use tutti_midi_file::smf::Time;
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// # let sequence = file.sequences().next().unwrap();
    /// # let Time::Metrical(metrical) = sequence.time() else { panic!() };
    /// assert_eq!(metrical.meter_map().signature_at(Beat::new(0.0)).beats_per_bar().get(), 4);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn meter_map(&self) -> &MeterMap {
        &self.meter
    }

    /// Returns the time signatures left out of the meter, such as one with a top number of 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::smf::Time;
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// # let sequence = file.sequences().next().unwrap();
    /// # let Time::Metrical(metrical) = sequence.time() else { panic!() };
    /// assert!(metrical.invalid_time_signatures().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn invalid_time_signatures(&self) -> &[InvalidTimeSignature] {
        &self.refused
    }
}

/// The timing of a sequence that counts in video frames.
///
/// A tick is a fixed part of a second, set by a frame rate and ticks per frame (SMF 1.0 section
/// 2.1). Tempo and time signature events place nothing here, so there is no tempo map or meter.
#[derive(Clone, Copy, Debug)]
pub struct Smpte {
    frames_per_second: FrameRate,
    ticks_per_frame: TicksPerFrame,
}

impl Smpte {
    /// Returns the frame rate.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::Time;
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format, FrameRate, TicksPerFrame};
    /// # use tutti_midi_file::smf::track::Track;
    /// # // 25 frames a second, 40 ticks a frame: a tick is a millisecond.
    /// # let division = Division::Smpte { frames_per_second: FrameRate::Fps25, ticks_per_frame: TicksPerFrame::new(40).unwrap() };
    /// # let file = Smf::new(division, Format::Format0(FirstTrack::new(Track::new())))?;
    /// # let Time::Smpte(smpte) = file.sequences().next().unwrap().time() else { panic!() };
    /// assert_eq!(smpte.frames_per_second(), tutti_music::SmpteFrameRate::Fps25);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn frames_per_second(self) -> SmpteFrameRate {
        self.frames_per_second.into()
    }

    /// Returns the number of ticks in a frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::Time;
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format, FrameRate, TicksPerFrame};
    /// # use tutti_midi_file::smf::track::Track;
    /// # // 25 frames a second, 40 ticks a frame: a tick is a millisecond.
    /// # let division = Division::Smpte { frames_per_second: FrameRate::Fps25, ticks_per_frame: TicksPerFrame::new(40).unwrap() };
    /// # let file = Smf::new(division, Format::Format0(FirstTrack::new(Track::new())))?;
    /// # let Time::Smpte(smpte) = file.sequences().next().unwrap().time() else { panic!() };
    /// assert_eq!(smpte.ticks_per_frame().get(), 40);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn ticks_per_frame(self) -> TicksPerFrame {
        self.ticks_per_frame
    }

    /// Returns the seconds from the start to `tick`.
    ///
    /// A second holds `frames per second * ticks per frame` ticks. The rate 29.97 is exactly
    /// 30000/1001 (SMF 1.0 section 2.1, where -29 stands for it).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::Time;
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format, FrameRate, TicksPerFrame};
    /// # use tutti_midi_file::smf::track::Track;
    /// # // 25 frames a second, 40 ticks a frame: a tick is a millisecond.
    /// # let division = Division::Smpte { frames_per_second: FrameRate::Fps25, ticks_per_frame: TicksPerFrame::new(40).unwrap() };
    /// # let file = Smf::new(division, Format::Format0(FirstTrack::new(Track::new())))?;
    /// # let Time::Smpte(smpte) = file.sequences().next().unwrap().time() else { panic!() };
    /// assert_eq!(smpte.seconds_at(Tick::new(1_500)).get(), 1.5);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        let (frames, per) = self.frames_per_second().ratio();
        let ticks = frames * u64::from(self.ticks_per_frame.get());
        Seconds::new(tick.get() as f64 * per as f64 / ticks as f64)
    }
}

/// Tracks that play together on one timeline, borrowed from an [`Smf`].
///
/// A format 0 or 1 file has one sequence holding all its tracks. A format 2 file has one per track
/// ([`Smf::sequences`]).
///
/// Ask it what its ticks mean with [`time`](Self::time), and for its events in order.
///
/// SMF 1.0 section 2.1: a track chunk, or the tracks of a format 1 file, played as one timeline.
///
/// # Examples
///
/// Each event with its time in seconds:
///
/// ```
/// # use tutti_midi_file::{Smf, Tick};
/// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
/// # use tutti_midi_file::smf::track::Track;
/// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
/// # // One quarter note of middle C at 480 ticks per quarter note.
/// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
/// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
/// # let sequence = file.sequences().next().unwrap();
/// let seconds: Vec<f64> = sequence.events_in_seconds().map(|(at, _event)| at.get()).collect();
/// // The default tempo and time signature, the key press, then its release.
/// assert_eq!(seconds, [0.0, 0.0, 0.0, 0.5]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Sequence<'a> {
    pub(super) time: &'a Time,
    pub(super) tracks: &'a [Track],
    pub(super) number: u16,
}

impl<'a> Sequence<'a> {
    /// Returns what the ticks mean.
    ///
    /// Beat time has the tempo map and meter; frame time has the frame rate.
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
    /// # let sequence = file.sequences().next().unwrap();
    /// assert_eq!(sequence.time().seconds_at(Tick::new(960)).get(), 1.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn time(self) -> &'a Time {
        self.time
    }

    /// Returns the [`Division`]: what a tick lasts.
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
    /// # let sequence = file.sequences().next().unwrap();
    /// assert_eq!(sequence.division().word(), 480);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn division(self) -> Division {
        self.time.division()
    }

    /// Returns the sequence's number.
    ///
    /// It is the one its Sequence Number event gives, or else its place in the file, from 0. Two
    /// sequences may carry the same number. A file with one timeline uses its first track's.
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
    /// # let sequence = file.sequences().next().unwrap();
    /// assert_eq!(sequence.number(), 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn number(self) -> u16 {
        self.number
    }

    /// Returns the sequence's tracks.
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
    /// # let sequence = file.sequences().next().unwrap();
    /// assert_eq!(sequence.tracks().len(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn tracks(self) -> &'a [Track] {
        self.tracks
    }

    /// Returns the tick where the sequence ends: the latest end of its tracks.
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
    /// # let sequence = file.sequences().next().unwrap();
    /// assert_eq!(sequence.end_of_track(), Tick::new(480));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn end_of_track(self) -> Tick {
        self.tracks
            .iter()
            .map(Track::end_of_track)
            .max()
            .unwrap_or_default()
    }

    /// Returns the tempo map that places the sequence on beats, for
    /// [`timeline`](Self::timeline) and [`beat_at`](Self::beat_at).
    ///
    /// In beat time it is the file's own ([`Metrical::tempo_map`]). A sequence in frame time has
    /// none, so it is 120 beats per minute throughout, what a reader assumes of a file that sets
    /// no tempo (SMF 1.0 section 2.2).
    ///
    /// In frame time this allocates.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Beat;
    ///
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(Track::new())))?;
    /// let sequence = file.sequences().next().expect("a file has a sequence");
    /// assert_eq!(sequence.tempo_map().tempo_at(Beat::ZERO).get(), 120.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn tempo_map(self) -> Arc<TempoMap> {
        match self.time {
            Time::Metrical(metrical) => Arc::clone(&metrical.tempo_map),
            Time::Smpte(_) => Arc::new(TempoMap::constant(DEFAULT_TEMPO)),
        }
    }

    /// Returns the meter of the sequence: how many beats make a bar, from where.
    ///
    /// In beat time it is the file's own ([`Metrical::meter_map`]). A sequence in frame time has
    /// none, so it is 4/4 throughout, as for a file that sets no time signature (SMF 1.0
    /// section 2.2).
    ///
    /// This allocates.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Beat;
    ///
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(Track::new())))?;
    /// let sequence = file.sequences().next().expect("a file has a sequence");
    /// assert_eq!(sequence.meter_map().signature_at(Beat::ZERO).beats_per_bar().get(), 4);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn meter_map(self) -> MeterMap {
        match self.time {
            Time::Metrical(metrical) => metrical.meter.clone(),
            Time::Smpte(_) => MeterMap::default(),
        }
    }

    /// Returns where `tick` falls, in quarter notes (beats), as [`events`](Self::events) places
    /// it. `tempo` matters only for frame time, where it turns seconds into beats.
    ///
    /// The beat where the file ends is that of [`end_of_track`](Self::end_of_track).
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
    /// let sequence = file.sequences().next().expect("a file has a sequence");
    /// let tempo = sequence.tempo_map();
    /// let end = sequence.beat_at(sequence.end_of_track(), &tempo);
    /// assert_eq!(end.get(), 1.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn beat_at(self, tick: Tick, tempo: &TempoMap) -> Beat {
        match self.time {
            Time::Metrical(metrical) => metrical.beat_at(tick),
            Time::Smpte(smpte) => tempo.beat_at_seconds(smpte.seconds_at(tick)),
        }
    }

    /// Returns every event with its time in seconds, in time order.
    ///
    /// Events at one tick come out in track order, then in their order within the track.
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
    /// # let sequence = file.sequences().next().unwrap();
    /// let (last, _release) = sequence.events_in_seconds().last().unwrap();
    /// assert_eq!(last.get(), 0.5);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn events_in_seconds(self) -> impl Iterator<Item = (Seconds, &'a Event)> {
        merged(self.tracks)
            .into_iter()
            .map(move |(tick, event)| (self.time.seconds_at(tick), event))
    }

    /// Returns every event with its position in beats, in time order.
    ///
    /// The order is that of [`events_in_seconds`](Self::events_in_seconds). `tempo` matters only
    /// for frame time, where it turns seconds into beats.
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
    /// # let sequence = file.sequences().next().unwrap();
    /// let (beat, _release) = sequence.events(&sequence.tempo_map()).last().unwrap();
    /// assert_eq!(beat.get(), 1.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn events<'t>(
        self,
        tempo: &'t TempoMap,
    ) -> impl Iterator<Item = (Beat, &'a Event)> + use<'a, 't> {
        merged(self.tracks)
            .into_iter()
            .map(move |(tick, event)| (self.beat_at(tick, tempo), event))
    }

    /// Returns the sequence as UMP packets with their positions in beats.
    ///
    /// This is what you play. The order and `tempo` work as in [`events`](Self::events), and every
    /// beat is finite.
    ///
    /// A channel message passes as its MIDI 1.0 packet on the first Group. A meta event is not a
    /// message, so it is left out: the tempo is in the [`tempo_map`](Metrical::tempo_map).
    ///
    /// A System Exclusive message ending in `F7` goes out as SysEx7 packets (M2-104 section 7.7),
    /// all at its beat.
    ///
    /// A split message (SMF 1.0 section 3.2) is an `F0` event without `F7`, then
    /// [`Escape`](crate::smf::sysex::Event::Escape) events. It goes out as a SysEx7 Start,
    /// Continues and End, at most six bytes each. Each packet sits at the beat of its event, so the
    /// pauses stay. A transmittable event between the parts ends it unfinished, as does the next
    /// `F0` or the end of the file.
    ///
    /// What has no packet is listed in [`Timeline::dropped`] with the
    /// [reason](crate::smf::timeline::Dropped): a lone `F7` escape, an unfinished split message, or
    /// one with a byte of 128 or more.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Beat;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let track = Track::new().note(Tick::new(480), Tick::new(960), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// let sequence = file.sequences().next().expect("a file has a sequence");
    /// let clip = sequence.timeline(&sequence.tempo_map());
    /// assert_eq!(clip.packets.len(), 2);
    /// assert_eq!(clip.packets[0].0, Beat::new(1.0));
    /// assert_eq!(clip.packets[1].0, Beat::new(2.0));
    /// assert!(clip.dropped.is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn timeline(self, tempo: &TempoMap) -> Timeline {
        Timeline::new(self.events(tempo))
    }

    /// Returns each track's packets separately, in track order.
    ///
    /// The rules are those of [`timeline`](Self::timeline).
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
    /// # let sequence = file.sequences().next().unwrap();
    /// let per_track: Vec<_> = sequence.timelines(&sequence.tempo_map()).collect();
    /// assert_eq!(per_track.len(), 1);
    /// assert_eq!(per_track[0].packets.len(), 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn timelines<'t>(
        self,
        tempo: &'t TempoMap,
    ) -> impl ExactSizeIterator<Item = Timeline> + use<'a, 't> {
        self.tracks
            .iter()
            .map(move |track| track.timeline_by(|tick| self.beat_at(tick, tempo)))
    }
}
