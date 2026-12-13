use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_units::Beat;

use super::{Event, Meta, PairedNote, Tick, Timeline, channel_packet, pair_notes};
#[cfg(doc)]
use super::{FirstTrack, Metrical, Pattern, Sequence, Smf};
use crate::OutOfOrderError;
use crate::ordered::Ordered;

/// The release velocity of a note's Note Off: the MIDI 1.0 default of 64.
pub(crate) const RELEASE_VELOCITY: U7 = U7::new(64).unwrap();

/// A track: events in order, each at an absolute [`Tick`], and where the track
/// ends.
///
/// A track is one `MTrk` chunk of a [`Smf`]. Of the four meta
/// events SMF 1.0 section 3.3 puts at the start of a track, the Track Name is
/// the track's field ([`named`](Self::named)), not an event. The Sequence
/// Number, the SMPTE Offset and the copyright notice are held beside the track
/// by a [`FirstTrack`] or a [`Pattern`], where the specification allows them, so
/// a track a file hands out carries none of them and cannot be placed where
/// they do not belong. The writer puts them at tick 0 before every event, in
/// this crate's order: copyright (section 3.3: "the first event in the first track
/// chunk"), Sequence Number, Track Name, SMPTE Offset; the specification does
/// not order the other three among themselves. They are written ahead of every
/// other event at tick 0, so a track read with a Set Tempo and then a Track
/// Name at tick 0 writes back with the Track Name first. So a track cannot
/// hold one late.
///
/// The builder methods ([`note`](Self::note), [`meta`](Self::meta),
/// [`push`](Self::push)) and [`Extend`] keep the events in tick order and the
/// end at or after the last one, so a track a caller builds is always ordered;
/// the fields are read through [`events`](Self::events) and
/// [`end`](Self::end).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Track {
    /// The Track Name's bytes.
    pub(crate) name: Option<Box<[u8]>>,
    /// The events and where the track ends.
    pub(crate) run: Ordered<Event>,
}

impl Track {
    /// An empty track, ending at tick 0. Events are added with the builder
    /// ([`note`](Self::note), [`meta`](Self::meta),
    /// [`push`](Self::push)) or by [`collect`](Iterator::collect)ing or
    /// [`extend`](Extend::extend)ing `(Tick, Event)` pairs.
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::{Meta, Track};
    /// use tutti_units::Bpm;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let track = Track::new()
    ///     .meta(Tick::new(0), Meta::tempo(Bpm::new(90.0).unwrap()).unwrap())
    ///     .note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap())
    ///     .note(Tick::new(480), Tick::new(960), MidiChannel::MIN, NoteNumber::new(64).unwrap(), U7::new(100).unwrap());
    /// assert_eq!(track.end(), Tick::new(960));
    /// assert_eq!(track.events().len(), 5);
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A track a decoder or converter assembled: events that are in order by
    /// construction. Not checked in release, so only those call it; a track a
    /// caller builds goes through the ordering builders.
    pub(crate) fn from_read(events: Vec<(Tick, Event)>, end: Tick) -> Self {
        Self {
            name: None,
            run: Ordered::from_read(events, end),
        }
    }

    /// The events, in file order; their ticks do not decrease.
    #[must_use]
    pub fn events(&self) -> &[(Tick, Event)] {
        self.run.events()
    }

    /// Where the track ends: an SMF's End of Track. Not before the last event.
    #[must_use]
    pub fn end(&self) -> Tick {
        self.run.end()
    }

    /// A note: a Note On at `start` and its Note Off at `end`, on `channel`.
    /// The Note Off carries the MIDI release velocity of 64, which means none.
    /// An `end` before `start` is `start`: a note of no length.
    ///
    /// Events are placed in tick order, after the events already at their
    /// tick, so notes may be added in any order, overlap, or start together
    /// (a chord). At one tick the events are in the order they were added: a
    /// Note Off lands before the Note On of a note that starts where it ends
    /// only when its note was added first.
    ///
    /// A track names no Group, so a note in another Group is not a program:
    ///
    /// ```compile_fail
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::Track;
    /// use tutti_ump::{Address, MidiGroup};
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let second_group = Address { group: MidiGroup::new(1).unwrap(), channel: MidiChannel::MIN };
    /// let _ = Track::new().note(Tick::new(0), Tick::new(1), second_group, NoteNumber::new(60).unwrap(), U7::new(64).unwrap());
    /// ```
    #[must_use]
    pub fn note(
        mut self,
        start: Tick,
        end: Tick,
        channel: MidiChannel,
        note: NoteNumber,
        velocity: U7,
    ) -> Self {
        self.run.place(
            start,
            Event::Midi {
                channel,
                message: tutti_midi1::channel_voice::ChannelVoice::note_on(note, velocity),
            },
        );
        self.run.place(
            end.max(start),
            Event::Midi {
                channel,
                message: tutti_midi1::channel_voice::ChannelVoice::note_off(note, RELEASE_VELOCITY),
            },
        );
        self
    }

    /// A meta event at `tick`, placed in tick order as [`note`](Self::note) is.
    /// This is the one way to add a tempo: `.meta(tick, Meta::tempo(bpm))`.
    ///
    /// A second Set Tempo at the same tick is kept, after the first, and not
    /// refused (an SMF may hold any number): the later one governs the file's
    /// [`tempo_map`](Metrical::tempo_map), as a sequencer applying them in order
    /// would.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::{Meta, Track};
    /// use tutti_units::Bpm;
    ///
    /// let track = Track::new().meta(Tick::new(0), Meta::tempo(Bpm::new(90.0).unwrap()).unwrap());
    /// assert_eq!(track.events().len(), 1);
    /// ```
    #[must_use]
    pub fn meta(mut self, tick: Tick, meta: Meta) -> Self {
        self.run.place(tick, meta.into());
        self
    }

    /// Appends `event` at `tick`: a [`Event`] or a [`Meta`]. Where [`note`](Self::note)
    /// places an event by its tick, this one is the strict door: the track's
    /// events do not go back in time. The track's end moves to `tick` if it is
    /// past it.
    ///
    /// # Errors
    ///
    /// [`OutOfOrderError`] if `tick` is before the last event's, naming both; the
    /// event is not added.
    pub fn push(
        mut self,
        tick: Tick,
        event: impl Into<Event>,
    ) -> std::result::Result<Self, OutOfOrderError> {
        self.run.push(tick, event.into())?;
        Ok(self)
    }

    /// The track ends at `end`, or where it ends already if that is later: the
    /// end is never before the last event, so a track stays as ordered as the
    /// constructors need it. An SMF's End of Track is written there.
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::Track;
    ///
    /// let track = Track::new().ending_at(Tick::new(1_920));
    /// assert_eq!(track.end(), Tick::new(1_920));
    /// assert_eq!(track.ending_at(Tick::new(0)).end(), Tick::new(1_920));
    /// ```
    #[must_use]
    pub fn ending_at(mut self, end: Tick) -> Self {
        self.run.end_at_least(end);
        self
    }

    /// The track's Track Name is `name` (replacing the one it has), written at
    /// tick 0 (SMF 1.0 section 3.3: it appears at time 0). The name of a format
    /// 0 track or of the first track of a format 1 file names the sequence.
    #[must_use]
    pub fn named(mut self, name: &str) -> Self {
        self.name = Some(name.as_bytes().into());
        self
    }

    /// The track's name as the file stores it (no encoding is declared), if it
    /// has one.
    #[must_use]
    pub fn name_bytes(&self) -> Option<&[u8]> {
        self.name.as_deref()
    }

    /// The events with the channel each belongs to (SMF 1.0 section 3.3, MIDI
    /// Channel Prefix): a channel message its own, and a SysEx or meta event
    /// the channel of the prefix before it, effective until the next channel
    /// message or prefix; `None` with no prefix in effect. A prefix event
    /// itself is `None`: it names the events that follow it.
    pub fn events_with_channel(&self) -> impl Iterator<Item = (Tick, &Event, Option<MidiChannel>)> {
        let mut prefix = None;
        self.events().iter().map(move |(tick, event)| {
            let channel = match event {
                Event::Midi { channel, .. } => {
                    prefix = None;
                    Some(*channel)
                }
                Event::Meta(Meta::ChannelPrefix(crate::smf::ChannelPrefix { channel, .. })) => {
                    prefix = Some(*channel);
                    None
                }
                _ => prefix,
            };
            (*tick, event, channel)
        })
    }

    /// The track's events as the packets a clip plays, at their beats for a
    /// file of division `ticks_per_quarter`, in the track's order. The rule is
    /// [`Sequence::timeline`]'s.
    pub fn timeline(&self, ticks_per_quarter: TicksPerQuarterNote) -> Timeline {
        self.timeline_by(|tick| tick.beats(ticks_per_quarter))
    }

    /// The track's events as the packets a clip plays, at the beats `beat_at`
    /// gives their ticks, in the track's order.
    pub(super) fn timeline_by(&self, beat_at: impl Fn(Tick) -> Beat) -> Timeline {
        Timeline::new(
            self.events()
                .iter()
                .map(|(tick, event)| (beat_at(*tick), event)),
        )
    }

    /// The track's name, if it has one and it is UTF-8 text
    /// ([`name_bytes`](Self::name_bytes) is the bytes).
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        std::str::from_utf8(self.name.as_deref()?).ok()
    }

    /// The track's notes, a Note On paired with its Note Off, in order of
    /// onset and then `(group, channel, note)`.
    ///
    /// Pairing is keyed on `(group, channel, note)`: a Note Off only closes a
    /// Note On on the same group and channel, overlapping identical notes close
    /// last-on first-off, and a note still open at the track's end is dropped
    /// (its length is unknowable). A MIDI 1.0 Note On at velocity 0 is a Note
    /// Off, as the MIDI 1.0 specification says; a MIDI 2.0 one is neither a
    /// start nor an end.
    ///
    /// The order is by onset, which a Note Off decides, so the iterator is over the
    /// notes paired and sorted when it is made: each call walks the whole
    /// track and allocates the list.
    pub fn notes(&self) -> impl ExactSizeIterator<Item = PairedNote> {
        pair_notes(
            self.events()
                .iter()
                .filter_map(|(tick, event)| match event {
                    Event::Midi { channel, message } => {
                        Some((*tick, channel_packet(*channel, *message)))
                    }
                    _ => None,
                }),
        )
    }
}

/// A track of the events, in tick order: a stable sort, so events at one tick
/// stay in the order given. Ends at the last of them.
impl FromIterator<(Tick, Event)> for Track {
    fn from_iter<I: IntoIterator<Item = (Tick, Event)>>(events: I) -> Self {
        let mut track = Track::new();
        track.extend(events);
        track
    }
}

/// Adds the events, then puts the track in tick order (a stable sort, so
/// events at one tick stay in the order added) and moves its end to the last
/// event's if that is past it.
impl Extend<(Tick, Event)> for Track {
    fn extend<I: IntoIterator<Item = (Tick, Event)>>(&mut self, events: I) {
        self.run.extend(events);
    }
}
