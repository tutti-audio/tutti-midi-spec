//! MIDI 2.0 Clip Files (`.midi2`): one stretch of music as UMP packets (M2-116).
//!
//! A [`Clip`](crate::Clip) has a [`ConfigurationHeader`] that sets up the instrument and a
//! [`SequenceData`] with the music.
//!
//! It also states how many ticks make a quarter note: the DCTPQ.

use alloc::sync::Arc;
use alloc::vec::Vec;

use tutti_midi_ci::profile_configuration::clip_file::SetProfileOn;
use tutti_tempo::TempoMap;

use tutti_midi1::U7;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_ump::flex::{Data, Setup};
use tutti_ump::stream::Stream;
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_ump::{Address, Group, Message, Ump, Unknown};
use tutti_units::{Beat, Bpm};

use crate::events::OutOfOrderError;
use crate::ordered::Ordered;
use crate::smf::{Stated, pair_notes, tempo_map_of};
use crate::{Tick, events};

mod error;
pub(crate) mod file;
pub(crate) mod wire;

pub use error::{BuildError, Part, ReadError, Unsupported};
pub use wire::ParseError;

/// The messages at the start of a Clip File that set up the instrument.
///
/// They choose sounds and settings before the music starts, such as Bank Select, Program Change or
/// Set Profile On. The header may hold one Set Tempo and one Set Time Signature (M2-116 section 6).
///
/// These messages do not play as part of the music. The header counts its own ticks from the start
/// of the file. [`start_of_clip`](Self::start_of_clip) is where it ends, the time the file gives
/// the instrument to get ready (section 6.1).
///
/// # Examples
///
/// ```
/// use tutti_midi_file::Tick;
/// use tutti_midi_file::clip::ConfigurationHeader;
/// use tutti_midi1::{MidiChannel, U7, channel_voice};
/// use tutti_ump::Message;
///
/// let sound = Message::midi1(MidiChannel::MIN, channel_voice::Message::ProgramChange(U7::new(5).unwrap()));
/// let header = ConfigurationHeader::new().push(Tick::new(0), sound)?.start_of_clip_at_least(Tick::new(96));
/// assert_eq!(header.messages().len(), 1);
/// assert_eq!(header.start_of_clip(), Tick::new(96));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ConfigurationHeader {
    ordered: Ordered<Ump>,
}

impl ConfigurationHeader {
    /// Creates an empty header that ends at tick 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::clip::ConfigurationHeader;
    ///
    /// assert_eq!(ConfigurationHeader::new().start_of_clip(), Tick::new(0));
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A header a decoder assembled: in order by construction.
    pub(crate) fn from_read(messages: Vec<(Tick, Ump)>, end: Tick) -> Self {
        Self {
            ordered: Ordered::from_read(messages, end),
        }
    }

    /// Appends a message at `tick`, which must not be before the last one.
    ///
    /// The header's end moves to `tick` if it is past it.
    ///
    /// # Errors
    ///
    /// Returns [`OutOfOrderError`] if `tick` is before the last message, and the message is not
    /// added.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::clip::ConfigurationHeader;
    /// use tutti_midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::Message;
    ///
    /// let sound = Message::midi1(MidiChannel::MIN, channel_voice::Message::ProgramChange(U7::new(5).unwrap()));
    /// let header = ConfigurationHeader::new().push(Tick::new(10), sound)?;
    /// assert!(header.push(Tick::new(5), sound).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn push(mut self, tick: Tick, message: impl Into<Ump>) -> Result<Self, OutOfOrderError> {
        self.ordered.push(tick, message.into())?;
        Ok(self)
    }

    /// Moves the header's end, Start of Clip, to `start` or later.
    ///
    /// It never moves it before the last message. Leave time here if the instrument needs it to get
    /// ready.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::clip::ConfigurationHeader;
    ///
    /// let header = ConfigurationHeader::new().start_of_clip_at_least(Tick::new(96));
    /// assert_eq!(header.start_of_clip_at_least(Tick::new(1)).start_of_clip(), Tick::new(96));
    /// ```
    #[must_use]
    pub fn start_of_clip_at_least(mut self, start: Tick) -> Self {
        self.ordered.end_at_least(start);
        self
    }

    /// Adds a Set Profile On message, after those already at the start.
    ///
    /// It turns on a MIDI-CI Profile, an agreed set of behaviour, for the clip (M2-116 section
    /// 6.2). It is written at tick 0 with no Delta Clockstamp, and addressed to every device
    /// (Broadcast).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::profile_configuration::id;
    /// use tutti_midi_ci::profile_configuration::self as ci_profile;
    /// use tutti_midi_ci::profile_configuration::clip_file::SetProfileOn;
    /// use tutti_midi_file::clip::ConfigurationHeader;
    ///
    /// let on = SetProfileOn { destination: ci_profile::Destination::Group, profile: id::Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap() };
    /// let header = ConfigurationHeader::new().set_profile_on(on);
    /// assert!(header.profiles().eq([on]));
    /// ```
    #[must_use]
    pub fn set_profile_on(mut self, request: SetProfileOn) -> Self {
        let leading = wire::leading_profile_len(self.ordered.events());
        let payload = request.encode();
        for (offset, packet) in payload.packets(Group::MIN).enumerate() {
            self.ordered
                .insert_at(leading + offset, Tick::new(0), packet);
        }
        self
    }

    /// Returns the Set Profile On requests, in order.
    ///
    /// A file whose request cannot be read is refused when read, so each one here is whole.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::clip::ConfigurationHeader;
    ///
    /// assert_eq!(ConfigurationHeader::new().profiles().count(), 0);
    /// ```
    pub fn profiles(&self) -> impl Iterator<Item = SetProfileOn> + '_ {
        wire::profiles(self.set_profile_on_messages().iter().map(|&(_, ump)| ump))
            .inspect(|request| {
                // A header holds only Set Profile On messages that read: a
                // read file's are checked by `check_header` when it is built,
                // and `set_profile_on` writes whole ones.
                debug_assert!(request.is_ok(), "a built header's profiles read");
            })
            .flatten()
    }

    /// Returns the Set Profile On messages as packets, each with its tick.
    ///
    /// [`profiles`](Self::profiles) returns them decoded.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::clip::ConfigurationHeader;
    ///
    /// assert!(ConfigurationHeader::new().set_profile_on_messages().is_empty());
    /// ```
    #[must_use]
    pub fn set_profile_on_messages(&self) -> &[(Tick, Ump)] {
        let packets = self.ordered.events();
        &packets[..wire::leading_profile_len(packets)]
    }

    /// Returns every message with its tick in the header's own time, in order.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::clip::ConfigurationHeader;
    ///
    /// assert!(ConfigurationHeader::new().messages().is_empty());
    /// ```
    #[must_use]
    pub fn messages(&self) -> &[(Tick, Ump)] {
        self.ordered.events()
    }

    /// Returns the messages that set up the instrument, in order.
    ///
    /// These are the ones such as Bank Select and Program Change. Left out are the Set Profile On
    /// messages and the Set Tempo and Set Time Signature ones that make the clip's
    /// [tempo](crate::Clip::tempo_map) and [meter](crate::Clip::meter_map). A Set Tempo of 0 sets
    /// no tempo, so it is included.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::clip::ConfigurationHeader;
    /// use tutti_midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::Message;
    ///
    /// let sound = Message::midi1(MidiChannel::MIN, channel_voice::Message::ProgramChange(U7::new(5).unwrap()));
    /// let header = ConfigurationHeader::new().push(Tick::new(0), sound)?;
    /// assert_eq!(header.other_messages().count(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn other_messages(&self) -> impl Iterator<Item = (Tick, Ump)> + '_ {
        let leading = self.set_profile_on_messages().len();
        self.messages()[leading..]
            .iter()
            .copied()
            .filter(|&(_, ump)| matches!(Statement::from(ump), Statement::Unused))
    }

    /// Returns where the header ends, in its own ticks.
    ///
    /// It is the last message's tick plus the wait before Start of Clip, or 0 for a header that
    /// asks for no time.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::clip::ConfigurationHeader;
    ///
    /// let header = ConfigurationHeader::new().start_of_clip_at_least(Tick::new(48));
    /// assert_eq!(header.start_of_clip(), Tick::new(48));
    /// ```
    #[must_use]
    pub fn start_of_clip(&self) -> Tick {
        self.ordered.end()
    }
}

/// The music of a Clip File: UMP packets in time order.
///
/// Each is at a tick counted from Start of Clip, and the clip has an end (M2-116 section 7).
///
/// Packets are kept as given, with no conversion between MIDI 1.0 and 2.0. A MIDI 1.0 Note On with
/// velocity 0 stays one.
///
/// # Examples
///
/// ```
/// # use tutti_midi_file::Tick;
/// # use tutti_midi_file::clip::SequenceData;
/// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
/// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
/// // One note is a Note On and a Note Off.
/// assert_eq!(sequence.events().len(), 2);
/// assert_eq!(sequence.end_of_clip(), Tick::new(96));
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SequenceData {
    ordered: Ordered<Ump>,
}

impl SequenceData {
    /// Creates an empty sequence that ends at tick 0.
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::clip::SequenceData;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let sequence = SequenceData::new()
    ///     .note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap())
    ///     .note(Tick::new(96), Tick::new(192), MidiChannel::MIN, NoteNumber::new(64).unwrap(), U7::new(100).unwrap());
    /// assert_eq!(sequence.end_of_clip(), Tick::new(192));
    /// assert_eq!(sequence.events().len(), 4);
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A sequence a decoder or converter assembled: in order by construction.
    pub(crate) fn from_read(events: Vec<(Tick, Ump)>, end: Tick) -> Self {
        Self {
            ordered: Ordered::from_read(events, end),
        }
    }

    /// Adds a note: the key goes down at `start` and comes up at `end`.
    ///
    /// `address` is a Group and channel; a bare [`MidiChannel`](tutti_midi1::MidiChannel) means the
    /// first Group. The release has velocity 64 ("unspecified").
    ///
    /// If `end` is before `start` the note has no length. Notes can be added in any order, overlap
    /// or start together. Events stay in time order, and those at one tick in the order added.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::Tick;
    /// # use tutti_midi_file::clip::SequenceData;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// assert_eq!(sequence.notes().count(), 1);
    /// ```
    #[must_use]
    pub fn note(
        mut self,
        start: Tick,
        end: Tick,
        address: impl Into<Address>,
        note: NoteNumber,
        velocity: U7,
    ) -> Self {
        let address = address.into();
        self.ordered.place(
            start,
            Message::midi1(
                address,
                tutti_midi1::channel_voice::Message::note_on(note, velocity),
            )
            .into(),
        );
        self.ordered.place(
            end.max(start),
            Message::midi1(
                address,
                tutti_midi1::channel_voice::Message::note_off(
                    note,
                    tutti_midi1::channel_voice::DEFAULT_RELEASE_VELOCITY,
                ),
            )
            .into(),
        );
        self
    }

    /// Appends a packet at `tick`, which must not be before the last one.
    ///
    /// The message is a [`Message`] or any [`Ump`]. Unlike [`note`](Self::note) this does not
    /// reorder. The clip's end moves to `tick` if it is past it.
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
    /// use tutti_midi_file::clip::SequenceData;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::{self, NoteNumber};
    /// use tutti_ump::Message;
    ///
    /// let on = Message::midi1(MidiChannel::MIN, channel_voice::Message::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap()));
    /// let sequence = SequenceData::new().push(Tick::new(10), on)?;
    /// assert!(sequence.push(Tick::new(5), on).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn push(mut self, tick: Tick, message: impl Into<Ump>) -> Result<Self, OutOfOrderError> {
        self.ordered.push(tick, message.into())?;
        Ok(self)
    }

    /// Returns the tick where the clip ends, never before the last event.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::Tick;
    /// # use tutti_midi_file::clip::SequenceData;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// assert_eq!(sequence.end_of_clip(), Tick::new(96));
    /// ```
    #[must_use]
    pub fn end_of_clip_at_least(mut self, end: Tick) -> Self {
        self.ordered.end_at_least(end);
        self
    }

    /// Returns the packets in time order, each with its tick.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::Tick;
    /// # use tutti_midi_file::clip::SequenceData;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// assert_eq!(sequence.events()[1].0, Tick::new(96));
    /// ```
    #[must_use]
    pub fn events(&self) -> &[(Tick, Ump)] {
        self.ordered.events()
    }

    /// Returns the tick at which the clip ends, never before the last event.
    #[must_use]
    pub fn end_of_clip(&self) -> Tick {
        self.ordered.end()
    }

    /// Returns the notes, each a key press with its release.
    ///
    /// They are paired and ordered as [`Track::notes`](crate::smf::track::Track::notes) does. Each
    /// call walks the whole sequence and allocates.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::Tick;
    /// # use tutti_midi_file::clip::SequenceData;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// let note = sequence.notes().next().unwrap();
    /// assert_eq!((note.start, note.end), (Tick::new(0), Tick::new(96)));
    /// ```
    pub fn notes(&self) -> impl ExactSizeIterator<Item = events::Note> {
        pair_notes(self.ordered.events().iter().copied())
    }
}

/// A sequence of the events, in tick order: a stable sort, so events at one
/// tick stay in the order given. Ends at the last of them.
impl FromIterator<(Tick, Ump)> for SequenceData {
    fn from_iter<I: IntoIterator<Item = (Tick, Ump)>>(events: I) -> Self {
        let mut sequence = SequenceData::new();
        sequence.extend(events);
        sequence
    }
}

/// Adds the events, then puts the sequence in tick order (a stable sort, so
/// events at one tick stay in the order added) and moves its end to the last
/// event's if that is past it.
impl Extend<(Tick, Ump)> for SequenceData {
    fn extend<I: IntoIterator<Item = (Tick, Ump)>>(&mut self, events: I) {
        self.ordered.extend(events);
    }
}

/// A clip's music as packets with their positions in beats.
///
/// Returned by [`Clip::timeline`](crate::Clip::timeline). Its tempo and time signature come from
/// the messages of M2-116 sections 6.1 and 7.
#[derive(Clone, Debug, PartialEq, Default)]
#[must_use = "`unknown` lists the packets that are not played"]
#[non_exhaustive]
pub struct Timeline {
    /// The packets in time order, each with its beat.
    pub packets: Vec<(Beat, Ump)>,
    /// Packets that are no defined message, each with its beat, in order.
    pub unknown: Vec<(Beat, Unknown)>,
}

/// What a Clip File's message says of its timeline: the one place that decides
/// which messages the tempo map and the meter are built from.
pub(crate) enum Statement {
    /// A Set Tempo with a tempo: a step of the tempo map. A Set Tempo of 0
    /// (M2-104 section 7.5.3) names no tempo and makes no step.
    Tempo(Bpm),
    /// A Set Time Signature: a change of the meter, or a time signature it
    /// refuses.
    Meter(Stated),
    /// A message the tempo map and the meter do not read.
    Unused,
}

/// What `ump` says of the timeline.
impl From<Ump> for Statement {
    fn from(ump: Ump) -> Self {
        match ump.decode() {
            Ok(Message::FlexData(_, Data::Setup(Setup::SetTempo(field)))) => {
                field.bpm().map_or(Self::Unused, Self::Tempo)
            }
            Ok(Message::FlexData(_, Data::Setup(Setup::SetTimeSignature(field)))) => {
                Self::Meter(Stated::flex(&field))
            }
            _ => Self::Unused,
        }
    }
}

/// The packets of `part` the format does not hold: a Utility message, the
/// file's own structure, a MIDI-CI Property Exchange message.
fn check_part(part: Part, messages: &[(Tick, Ump)]) -> Result<(), BuildError> {
    for (_, ump) in messages {
        let refusal = match ump.decode() {
            Ok(Message::Utility(_)) => Unsupported::Utility,
            Ok(Message::Stream(Stream::StartOfClip | Stream::EndOfClip)) => {
                Unsupported::StartOrEndOfClip
            }
            Ok(message) if wire::starts_property_exchange(&message) => {
                return Err(ParseError::PropertyExchange.into());
            }
            _ => continue,
        };
        return Err(BuildError::Unsupported {
            part,
            message: refusal,
        });
    }
    Ok(())
}

/// The tempo map of a clip: its Set Tempo messages as steps.
/// The time signatures a clip states and the beats they land on: the header's
/// at beat 0 (a Set Time Signature there holds from the sequence's first
/// beat, as its Set Tempo does), then the sequence's.
fn stated<'a>(
    ticks_per_quarter: TicksPerQuarterNote,
    header: &'a ConfigurationHeader,
    sequence: &'a SequenceData,
) -> impl Iterator<Item = (Beat, Stated)> + 'a {
    let header = header.messages().iter().map(|&(_, ump)| (Beat::ZERO, ump));
    let sequence = sequence
        .events()
        .iter()
        .map(move |&(tick, ump)| (tick.to_beats(ticks_per_quarter), ump));
    header
        .chain(sequence)
        .filter_map(|(beat, ump)| match Statement::from(ump) {
            Statement::Meter(stated) => Some((beat, stated)),
            _ => None,
        })
}

fn tempo_map(
    ticks_per_quarter: TicksPerQuarterNote,
    header: &ConfigurationHeader,
    sequence: &SequenceData,
) -> Result<Arc<TempoMap>, tutti_tempo::TempoError> {
    let set_tempo = |ump: &Ump| match Statement::from(*ump) {
        Statement::Tempo(bpm) => Some(bpm),
        _ => None,
    };
    // The header runs before the sequence, so its tempo is the one at tick 0
    // (a Set Tempo at tick 0 of the sequence, later in the stream, overrides
    // it).
    let from_header = header
        .messages()
        .iter()
        .filter_map(|(_, ump)| set_tempo(ump).map(|bpm| (Tick::new(0), bpm)));
    let from_sequence = sequence
        .events()
        .iter()
        .filter_map(|(tick, ump)| set_tempo(ump).map(|bpm| (*tick, bpm)));
    tempo_map_of(
        ticks_per_quarter,
        from_header.chain(from_sequence).collect(),
    )
}
