//! A track chunk of a Standard MIDI File (SMF 1.0 section 2.2, "Track Chunks"):
//! a [`Track`] of timed [`Event`]s.

use alloc::boxed::Box;
use alloc::vec::Vec;
use tutti_midi1::channel_voice::NoteNumber;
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

/// The release velocity of a note's Note Off: the MIDI 1.0 default of 64.
pub(crate) const RELEASE_VELOCITY: U7 = U7::new(64).unwrap();

/// One event in an SMF track: a MIDI 1.0 channel message, a System Exclusive
/// message or a meta event.
///
/// An SMF event has no Group, unlike a UMP packet.
///
/// SMF 1.0 section 2.1: `<MTrk event>` is a MIDI, SysEx or meta event.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A MIDI 1.0 channel voice message on `channel`.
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
    /// A System Exclusive event of any length.
    SysEx(sysex::Event),
    /// An SMF meta event.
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

/// A sequence of timed events: one `MTrk` chunk of an [`Smf`].
///
/// Each event is at an absolute [`Tick`], events are always in tick order, and
/// the track has an end position never before its last event. Build one with
/// [`Track::new`] and [`note`](Self::note), [`meta`](Self::meta),
/// [`push`](Self::push), [`named`](Self::named) and
/// [`end_of_track_at_least`](Self::end_of_track_at_least). A track holds its name but not the other
/// metadata that opens a track (Sequence Number, SMPTE Offset, copyright
/// notice); those belong to the file and are set with [`FirstTrack`] or
/// [`Pattern`]. The writer puts the metadata ahead of every other event at tick
/// 0, so a track read with a Set Tempo and then a Track Name at tick 0 writes
/// back with the Track Name first.
///
/// SMF 1.0 section 2.1, `<track data>` of an `MTrk` chunk.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Track {
    /// The Track Name's bytes.
    pub(crate) name: Option<Box<[u8]>>,
    /// The events and where the track ends.
    pub(crate) ordered: Ordered<Event>,
}

impl Track {
    /// An empty track, ending at tick 0. Events are added with the builder
    /// ([`note`](Self::note), [`meta`](Self::meta),
    /// [`push`](Self::push)) or by [`collect`](Iterator::collect)ing or
    /// [`extend`](Extend::extend)ing `(Tick, Event)` pairs.
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::meta;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_units::Bpm;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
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

    /// The events, in file order; their ticks do not decrease.
    #[must_use]
    pub fn events(&self) -> &[(Tick, Event)] {
        self.ordered.events()
    }

    /// Where the track ends: an SMF's End of Track. Not before the last event.
    #[must_use]
    pub fn end_of_track(&self) -> Tick {
        self.ordered.end()
    }

    /// Adds a note: a Note On at `start`, a Note Off at `end`, on `channel`.
    ///
    /// The Note Off has release velocity 64, the MIDI 1.0 value for
    /// "unspecified". If `end` is before `start` the note has no length. Events
    /// are inserted in tick order after any already at the same tick, so notes
    /// can be added in any order, overlap, or start together (a chord). A Note
    /// Off lands before the Note On of a note that starts where it ends only
    /// when its note was added first.
    ///
    /// A track names no Group, so a note in another Group is not a program:
    ///
    /// ```compile_fail
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_ump::{Address, Group};
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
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
                message: tutti_midi1::channel_voice::Message::note_off(note, RELEASE_VELOCITY),
            },
        );
        self
    }

    /// Adds a meta event, for example a tempo built with [`meta::Event::tempo`], at
    /// `tick`, in tick order as [`note`](Self::note) does.
    ///
    /// Several Set Tempo events at one tick are all kept, in the order added;
    /// the last one added is the one the file's
    /// [`tempo_map`](Metrical::tempo_map) uses.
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

    /// Adds `event` (an [`Event`] or a [`meta::Event`]) at `tick`, which must not be
    /// before the last event.
    ///
    /// Unlike [`note`](Self::note) it does not reorder, so it is the cheap way
    /// to append events that are already in order. The track's end moves to
    /// `tick` if `tick` is past it.
    ///
    /// # Errors
    ///
    /// Returns [`OutOfOrderError`] if `tick` is before the last event; the
    /// event is not added.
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

    /// Raises where the track ends (its End of Track event) to at least `end`; if a later
    /// event exists the track ends at that event instead.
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

    /// Sets the track's name, replacing any earlier one. It is written at tick
    /// 0. By convention the name of the first track of a format 0 or 1 file
    /// names the whole sequence (SMF 1.0 section 3.3).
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

    /// Returns the name as bytes in the file's own encoding, or `None`.
    #[must_use]
    pub fn track_name_bytes(&self) -> Option<&[u8]> {
        self.name.as_deref()
    }

    /// Returns each event with the channel it applies to: a channel message's
    /// own channel or, for a System Exclusive or meta event, the channel of the
    /// most recent MIDI Channel Prefix (SMF 1.0 section 3.3), or `None`.
    ///
    /// A prefix stays in effect until the next channel message or prefix. The
    /// prefix event itself is `None`: it names the events that follow it.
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

    /// Returns the track's playable events as UMP packets with their positions
    /// in beats, for a file with `ticks_per_quarter` ticks per quarter note, in
    /// the track's order. The rules are those of [`Sequence::timeline`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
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

    /// Returns the name if it is valid UTF-8; [`track_name_bytes`](Self::track_name_bytes)
    /// gives the raw bytes.
    #[must_use]
    pub fn track_name(&self) -> Option<&str> {
        core::str::from_utf8(self.name.as_deref()?).ok()
    }

    /// Returns the track's notes, each a Note On with the Note Off that ends
    /// it, ordered by start tick, then Group, channel and note number.
    ///
    /// A Note Off only closes a Note On on the same Group, channel and note.
    /// Overlapping notes of one pitch end last-on first-off, and a note still
    /// sounding at the end of the track is left out. A MIDI 1.0 Note On with
    /// velocity 0 counts as a Note Off, as MIDI 1.0 says; a MIDI 2.0 one is
    /// neither a start nor an end. Each call walks the whole track and
    /// allocates.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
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
