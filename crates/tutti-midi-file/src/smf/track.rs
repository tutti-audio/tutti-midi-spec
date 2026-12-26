//! A track: one list of timed events in a Standard MIDI File (SMF 1.0 section 2.2).

use alloc::boxed::Box;
use alloc::vec::Vec;
use tutti_midi1::channel_voice::{DEFAULT_RELEASE_VELOCITY, NoteNumber};
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_ump::{Message, Ump};
use tutti_units::Beat;

#[cfg(doc)]
use crate::Smf;
use crate::events::{self, OutOfOrderError};
use crate::ordered::Ordered;
#[cfg(doc)]
use crate::smf::header::{FirstTrack, Pattern};
use crate::smf::timeline::Timeline;
#[cfg(doc)]
use crate::smf::{Metrical, Sequence};
use crate::smf::{Tick, pair_notes};
use crate::smf::{meta, sysex};

/// One event in a track: a MIDI message, a System Exclusive message or a meta event.
///
/// A System Exclusive message is data a manufacturer defines. A meta event is a fact about the
/// song, such as its tempo, that is not sent to an instrument.
///
/// A file has no Group (the MIDI 2.0 port number), unlike a UMP packet.
///
/// SMF 1.0 section 2.1: `<MTrk event>` is a MIDI, SysEx or meta event.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A MIDI 1.0 channel message, such as a note.
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::track::Event;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::{self, NoteNumber};
    ///
    /// let message = channel_voice::Message::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// let event = Event::Midi { channel: MidiChannel::MIN, message };
    /// assert!(matches!(event, Event::Midi { channel, .. } if channel == MidiChannel::MIN));
    /// ```
    Midi {
        /// The channel the status byte names.
        channel: MidiChannel,
        /// The message.
        message: tutti_midi1::channel_voice::Message,
    },
    /// A System Exclusive event, of any length.
    SysEx(sysex::Event),
    /// A meta event.
    Meta(meta::Event),
}

impl From<meta::Event> for Event {
    fn from(meta: meta::Event) -> Self {
        Self::Meta(meta)
    }
}

/// The MIDI 1.0 packet of `message` on `channel` of the first Group.
pub(crate) fn channel_packet(
    channel: MidiChannel,
    message: tutti_midi1::channel_voice::Message,
) -> Ump {
    Message::midi1(channel, message).into()
}

/// A list of timed events, often one instrument's part.
///
/// Each event is at a [`Tick`] counted from the start. Events are always in tick order. The track
/// also has an end, never before its last event.
///
/// In a file this is one `MTrk` chunk (SMF 1.0 section 2.1).
///
/// A track holds its own name. The other items that open a track (Sequence Number, SMPTE Offset,
/// copyright notice) belong to the file: see [`FirstTrack`] and [`Pattern`].
///
/// Those items are written ahead of everything else at tick 0. So a track read with a Set Tempo and
/// then a Track Name there writes back with the name first.
///
/// # Examples
///
/// ```
/// use tutti_midi_file::Tick;
/// use tutti_midi_file::smf::track::Track;
/// use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
///
/// // Two notes at once: a chord.
/// let velocity = U7::new(100).unwrap();
/// let track = Track::new()
///     .note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), velocity)
///     .note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(64).unwrap(), velocity);
///
/// assert_eq!(track.notes().count(), 2);
/// assert_eq!(track.end_of_track(), Tick::new(480));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Track {
    /// The Track Name's bytes.
    pub(crate) name: Option<Box<[u8]>>,
    /// The events and where the track ends.
    pub(crate) ordered: Ordered<Event>,
}

impl Track {
    /// Creates an empty track that ends at tick 0.
    ///
    /// Add events with [`note`](Self::note), [`meta`](Self::meta) and [`push`](Self::push), or
    /// [`collect`](Iterator::collect) or [`extend`](Extend::extend) with `(Tick, Event)` pairs.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::meta;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Bpm;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::{DEFAULT_RELEASE_VELOCITY, NoteNumber};
    ///
    /// let track = Track::new()
    ///     .meta(Tick::new(0), meta::Event::tempo(Bpm::new(90.0).unwrap()).unwrap())
    ///     .note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap())
    ///     .note(Tick::new(480), Tick::new(960), MidiChannel::MIN, NoteNumber::new(64).unwrap(), U7::new(100).unwrap());
    /// assert_eq!(track.end_of_track(), Tick::new(960));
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
            ordered: Ordered::from_read(events, end),
        }
    }

    /// Returns the events in order, each with its tick.
    ///
    /// A note is two events here: one for the key going down, one for it coming up.
    /// [`notes`](Self::notes) pairs them.
    ///
    /// # Examples
    ///
    /// A file adds its default tempo and time signature to the two events of a note:
    ///
    /// ```
    /// use tutti_midi_file::{Smf, Tick};
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    ///
    /// let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// assert_eq!(track.events().len(), 2);
    ///
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// assert_eq!(file.tracks()[0].events().len(), 4);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn events(&self) -> &[(Tick, Event)] {
        self.ordered.events()
    }

    /// Returns the tick where the track ends.
    ///
    /// This is the file's End of Track event, never before the last event.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// assert_eq!(Track::new().end_of_track_at_least(Tick::new(960)).end_of_track(), Tick::new(960));
    /// ```
    #[must_use]
    pub fn end_of_track(&self) -> Tick {
        self.ordered.end()
    }

    /// Adds a note: the key goes down at `start` and comes up at `end`.
    ///
    /// This adds a Note On and a Note Off on `channel`, the Note Off with release velocity 64
    /// ("unspecified"). If `end` is before `start` the note has no length.
    ///
    /// Events are placed in tick order, after those already at that tick. So notes can be added in
    /// any order, overlap, or start together.
    ///
    /// Where one note ends and the next begins on the same tick, the first note's Note Off comes
    /// first only if that note was added first.
    ///
    /// # Examples
    ///
    /// A file's track has no Group (MIDI 2.0's port number), so a note in another Group does not
    /// compile:
    ///
    /// ```compile_fail
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_ump::{Address, Group};
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::{DEFAULT_RELEASE_VELOCITY, NoteNumber};
    ///
    /// let second_group = Address { group: Group::new(1).unwrap(), channel: MidiChannel::MIN };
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
        self.ordered.place(
            start,
            Event::Midi {
                channel,
                message: tutti_midi1::channel_voice::Message::note_on(note, velocity),
            },
        );
        self.ordered.place(
            end.max(start),
            Event::Midi {
                channel,
                message: tutti_midi1::channel_voice::Message::note_off(
                    note,
                    DEFAULT_RELEASE_VELOCITY,
                ),
            },
        );
        self
    }

    /// Adds a meta event, such as a tempo, at `tick`.
    ///
    /// It is placed in tick order, as [`note`](Self::note) does. Several Set Tempo events at one
    /// tick are all kept; the last one added is the one the [`tempo_map`](Metrical::tempo_map)
    /// uses.
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::meta;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Bpm;
    ///
    /// let track = Track::new().meta(Tick::new(0), meta::Event::tempo(Bpm::new(90.0).unwrap()).unwrap());
    /// assert_eq!(track.events().len(), 1);
    /// ```
    #[must_use]
    pub fn meta(mut self, tick: Tick, meta: meta::Event) -> Self {
        self.ordered.place(tick, meta.into());
        self
    }

    /// Appends an event at `tick`, which must not be before the last event.
    ///
    /// Unlike [`note`](Self::note) it does not reorder, so it is the cheap way to add events
    /// already in order. The event is an [`Event`] or a [`meta::Event`].
    ///
    /// # Errors
    ///
    /// Returns [`OutOfOrderError`] if `tick` is before the last event, and the event is not added.
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::meta;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Bpm;
    ///
    /// let tempo = meta::Event::tempo(Bpm::new(120.0).unwrap()).unwrap();
    /// let track = Track::new().push(Tick::new(10), tempo.clone())?;
    /// assert!(track.push(Tick::new(5), tempo).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn push(
        mut self,
        tick: Tick,
        event: impl Into<Event>,
    ) -> core::result::Result<Self, OutOfOrderError> {
        self.ordered.push(tick, event.into())?;
        Ok(self)
    }

    /// Moves the end of the track to `end` or later.
    ///
    /// It never moves the end before the last event.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// let track = Track::new().end_of_track_at_least(Tick::new(1_920));
    /// assert_eq!(track.end_of_track(), Tick::new(1_920));
    /// assert_eq!(track.end_of_track_at_least(Tick::new(0)).end_of_track(), Tick::new(1_920));
    /// ```
    #[must_use]
    pub fn end_of_track_at_least(mut self, end: Tick) -> Self {
        self.ordered.end_at_least(end);
        self
    }

    /// Sets the track's name, replacing any earlier one.
    ///
    /// The name of the first track of a format 0 or 1 file names the whole song (SMF 1.0 section
    /// 3.3).
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// let track = Track::new().named("Lead");
    /// assert_eq!(track.track_name(), Some("Lead"));
    /// ```
    #[must_use]
    pub fn named(mut self, name: &str) -> Self {
        self.name = Some(name.as_bytes().into());
        self
    }

    /// Returns the name as the bytes the file holds, or `None`.
    ///
    /// The specification names no text encoding. [`track_name`](Self::track_name) gives it as a
    /// string.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// assert_eq!(Track::new().named("Bass").track_name_bytes(), Some(&b"Bass"[..]));
    /// assert_eq!(Track::new().track_name_bytes(), None);
    /// ```
    #[must_use]
    pub fn track_name_bytes(&self) -> Option<&[u8]> {
        self.name.as_deref()
    }

    /// Returns each event with the channel it applies to.
    ///
    /// A channel message has its own channel. A System Exclusive or meta event has the one named by
    /// the latest MIDI Channel Prefix, a meta event that says which channel the following ones are
    /// about (SMF 1.0 section 3.3).
    ///
    /// A prefix lasts until the next channel message or prefix. The prefix event itself gets
    /// `None`.
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::meta;
    /// use tutti_midi_file::smf::meta::TextType;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_midi1::MidiChannel;
    ///
    /// let track = Track::new()
    ///     .meta(Tick::new(0), meta::Event::text(TextType::Text, "before"))
    ///     .meta(Tick::new(0), meta::Event::midi_channel_prefix(MidiChannel::MIN))
    ///     .meta(Tick::new(0), meta::Event::text(TextType::Text, "after"));
    /// let channels: Vec<_> = track.events_with_channel().map(|(_, _, channel)| channel).collect();
    /// // No prefix yet, the prefix itself, then the channel it names.
    /// assert_eq!(channels, [None, None, Some(MidiChannel::MIN)]);
    /// ```
    pub fn events_with_channel(&self) -> impl Iterator<Item = (Tick, &Event, Option<MidiChannel>)> {
        let mut prefix = None;
        self.events().iter().map(move |(tick, event)| {
            let channel = match event {
                Event::Midi { channel, .. } => {
                    prefix = None;
                    Some(*channel)
                }
                Event::Meta(meta::Event::MidiChannelPrefix(
                    crate::smf::meta::MidiChannelPrefix { channel, .. },
                )) => {
                    prefix = Some(*channel);
                    None
                }
                _ => prefix,
            };
            (*tick, event, channel)
        })
    }

    /// Returns the playable events as UMP packets at their positions in beats.
    ///
    /// A beat here is a quarter note, and `ticks_per_quarter` is the file's. The rules are those of
    /// [`Sequence::timeline`].
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::{DEFAULT_RELEASE_VELOCITY, NoteNumber};
    /// use tutti_ump::utility::TicksPerQuarterNote;
    /// use tutti_units::Beat;
    ///
    /// let track = Track::new().note(
    ///     Tick::new(480),
    ///     Tick::new(960),
    ///     MidiChannel::MIN,
    ///     NoteNumber::new(60).unwrap(),
    ///     U7::new(100).unwrap(),
    /// );
    /// let timeline = track.timeline(TicksPerQuarterNote::new(480).unwrap());
    /// assert_eq!(timeline.packets.len(), 2);
    /// assert_eq!(timeline.packets[0].0, Beat::new(1.0));
    /// assert_eq!(timeline.packets[1].0, Beat::new(2.0));
    /// ```
    pub fn timeline(&self, ticks_per_quarter: TicksPerQuarterNote) -> Timeline {
        self.timeline_by(|tick| tick.to_beats(ticks_per_quarter))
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

    /// Returns the name, if the file's bytes are valid UTF-8.
    ///
    /// [`track_name_bytes`](Self::track_name_bytes) gives the raw bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::track::Track;
    ///
    /// assert_eq!(Track::new().named("Bass").track_name(), Some("Bass"));
    /// ```
    #[must_use]
    pub fn track_name(&self) -> Option<&str> {
        core::str::from_utf8(self.name.as_deref()?).ok()
    }

    /// Returns the notes, each a key press with its release.
    ///
    /// Notes come in order of start tick, then Group, channel and note number. Each call walks the
    /// whole track and allocates.
    ///
    /// A release only ends a press of the same note on the same channel. Of two presses of one key
    /// that overlap, the later one ends first. A note never released is left out. A MIDI 1.0 Note
    /// On with velocity 0 is a release.
    ///
    /// A MIDI 2.0 Note On with velocity 0 is neither a press nor a release.
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::{DEFAULT_RELEASE_VELOCITY, NoteNumber};
    ///
    /// let track = Track::new().note(
    ///     Tick::new(0),
    ///     Tick::new(480),
    ///     MidiChannel::MIN,
    ///     NoteNumber::new(60).unwrap(),
    ///     U7::new(100).unwrap(),
    /// );
    /// let notes: Vec<_> = track.notes().collect();
    /// assert_eq!(notes.len(), 1);
    /// assert_eq!((notes[0].start, notes[0].end), (Tick::new(0), Tick::new(480)));
    /// ```
    pub fn notes(&self) -> impl ExactSizeIterator<Item = events::Note> {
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
        self.ordered.extend(events);
    }
}
