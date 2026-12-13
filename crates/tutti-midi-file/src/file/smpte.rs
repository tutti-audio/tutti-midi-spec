use tutti_music::SmpteFrameRate;
use tutti_tempo::TempoMap;
use tutti_units::Seconds;

#[cfg(doc)]
use super::{MetricalSequence, Timebase};
use super::{SmfEvent, SmfTimeline, StandardMidiFile, Tick, Track};
use crate::smf::SmfTicksPerFrame;

/// A [`StandardMidiFile`] whose ticks are fractions of a second and whose tracks
/// share one timeline ([`Timebase::Smpte`]): a frame rate and the ticks in a
/// frame.
#[derive(Clone, Copy, Debug)]
pub struct SmpteView<'a> {
    pub(super) file: &'a StandardMidiFile,
    pub(super) fps: SmpteFrameRate,
    pub(super) ticks_per_frame: SmfTicksPerFrame,
}

impl<'a> SmpteView<'a> {
    /// Frames per second.
    #[must_use]
    pub fn fps(self) -> SmpteFrameRate {
        self.fps
    }

    /// The resolution within a frame.
    #[must_use]
    pub fn ticks_per_frame(self) -> SmfTicksPerFrame {
        self.ticks_per_frame
    }

    /// Where the file ends: its longest track's end, at least where the last
    /// event lands.
    #[must_use]
    pub fn end(self) -> Tick {
        self.file.shared_end()
    }

    /// Seconds from the start of the file to `tick`: the tick over the ticks
    /// in a second, `fps * ticks per frame`, with 29.97 as 30000/1001.
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        smpte_seconds(self.fps, self.ticks_per_frame, tick)
    }

    /// Each track as the packets a clip plays, in track order, placed in beats
    /// over `tempo`: an event at `s` seconds lands on
    /// `tempo.beat_at_seconds(s)`, so a Set Tempo of the file moves nothing and
    /// the map alone sets the beats. The rule is [`Track::timeline`]'s.
    pub fn timelines<'t>(
        self,
        tempo: &'t TempoMap,
    ) -> impl ExactSizeIterator<Item = SmfTimeline> + use<'a, 't> {
        self.file.tracks.iter().map(move |track| {
            track.timeline_by(|tick| tempo.beat_at_seconds(self.seconds_at(tick)))
        })
    }

    /// Every event of the file's one timeline as `(seconds, event)`, in
    /// order: the tracks merged by tick, ties in track order and then in the
    /// track's own order.
    pub fn events(self) -> impl Iterator<Item = (Seconds, &'a SmfEvent)> {
        self.file
            .merged()
            .into_iter()
            .map(move |(tick, event)| (self.seconds_at(tick), event))
    }
}

/// A [`StandardMidiFile`] of independent sequences whose ticks are fractions of a
/// second ([`Timebase::SmpteSequences`]): a frame rate, the ticks in a frame
/// and no one timeline to merge.
#[derive(Clone, Copy, Debug)]
pub struct SmpteSequences<'a> {
    pub(super) file: &'a StandardMidiFile,
    pub(super) fps: SmpteFrameRate,
    pub(super) ticks_per_frame: SmfTicksPerFrame,
}

impl<'a> SmpteSequences<'a> {
    /// Frames per second.
    #[must_use]
    pub fn fps(self) -> SmpteFrameRate {
        self.fps
    }

    /// The resolution within a frame.
    #[must_use]
    pub fn ticks_per_frame(self) -> SmfTicksPerFrame {
        self.ticks_per_frame
    }

    /// The sequences, one per track in track order.
    pub fn sequences(self) -> impl ExactSizeIterator<Item = SmpteSequence<'a>> {
        let Self {
            file,
            fps,
            ticks_per_frame,
        } = self;
        file.tracks
            .iter()
            .enumerate()
            .map(move |(index, track)| SmpteSequence {
                track,
                fps,
                ticks_per_frame,
                number: file.openings[index].number_at(index),
            })
    }
}

/// One track of a [`SmpteSequences`] file.
#[derive(Clone, Copy, Debug)]
pub struct SmpteSequence<'a> {
    track: &'a Track,
    fps: SmpteFrameRate,
    ticks_per_frame: SmfTicksPerFrame,
    number: u16,
}

impl<'a> SmpteSequence<'a> {
    /// The sequence's number, as [`MetricalSequence::number`].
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

    /// Seconds from the start of the sequence to `tick` (as
    /// [`SmpteView::seconds_at`]).
    #[must_use]
    pub fn seconds_at(self, tick: Tick) -> Seconds {
        smpte_seconds(self.fps, self.ticks_per_frame, tick)
    }

    /// The sequence as the packets a clip plays, placed in beats over
    /// `tempo` ([`SmpteView::timelines`]).
    pub fn timeline(self, tempo: &TempoMap) -> SmfTimeline {
        self.track
            .timeline_by(|tick| tempo.beat_at_seconds(self.seconds_at(tick)))
    }

    /// The sequence's events as `(seconds, event)`, in the track's order.
    pub fn events(self) -> impl Iterator<Item = (Seconds, &'a SmfEvent)> {
        self.track
            .events()
            .iter()
            .map(move |(tick, event)| (self.seconds_at(*tick), event))
    }
}

/// Seconds of `tick` in SMPTE time: the tick over the ticks in a second,
/// `fps * ticks per frame`, with 29.97 as 30000/1001. A Set Tempo moves no tick.
pub(crate) fn smpte_seconds(
    fps: SmpteFrameRate,
    ticks_per_frame: SmfTicksPerFrame,
    tick: Tick,
) -> Seconds {
    // The header's -29 is 29.97: the specification says "-29 corresponds to 30
    // drop frame", the 30 drop-frame rate being 30000/1001.
    let (frames, per) = fps.ratio();
    let ticks = frames * u64::from(ticks_per_frame.get());
    Seconds::new(tick.0 as f64 * per as f64 / ticks as f64)
}
