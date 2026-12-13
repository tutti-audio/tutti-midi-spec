//! MIDI 2.0 Clip Files (M2-116, `.midi2`): one clip of UMP messages.
//!
//! A [`Clip`] has a [`ConfigurationHeader`] of messages that set up the
//! receiver, a [`Sequence`] of timed messages, and the number of ticks per
//! quarter note (the DCTPQ) that gives the ticks their length.

use std::collections::HashMap;
use std::sync::Arc;
use tutti_ump::flex;

use tutti_midi_ci::profile::SetProfileOn;
use tutti_music::MeterMap;
use tutti_tempo::TempoMap;

use tutti_midi1::U7;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::system::{self, RealTime};
use tutti_ump::Form;
use tutti_ump::flex::{Data, Setup};
use tutti_ump::stream::Stream;
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_ump::{Address, Message, MidiGroup, Ump, Unknown};
use tutti_units::{Beat, Bpm, Seconds};

use crate::ordered::Ordered;
use crate::smf::{Stated, meter_of, pair_notes, tempo_map_of};
use crate::{InvalidTimeSignature, OutOfOrderError, PairedNote, Tick, TooLargeError};

mod error;
pub(crate) mod wire;

pub use error::{BuildError, Part, ReadError, RefusalError};
pub use wire::ParseError;

/// The release velocity of a note's Note Off: the MIDI 1.0 default of 64.
const RELEASE_VELOCITY: U7 = U7::new(64).unwrap();

/// The messages at the start of a Clip File that set up a receiver before the
/// music begins: Set Profile On, Bank Select, Program Change, volume, System
/// Exclusive, and at most one Set Tempo and one Set Time Signature (M2-116
/// section 6).
///
/// They do not play at the start of the clip. The header has its own timeline,
/// counted from the start of the file in ticks of the DCTPQ; its end,
/// [`start_of_clip`](Self::start_of_clip), is the time the file reserves for the
/// receiver to configure itself (section 6.1: the Delta Clockstamps up to and
/// including the one for Start of Clip add up to that time).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ConfigurationHeader {
    run: Ordered<Ump>,
}

impl ConfigurationHeader {
    /// Creates an empty header that ends at tick 0.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A header a decoder assembled: in order by construction.
    pub(crate) fn from_read(messages: Vec<(Tick, Ump)>, end: Tick) -> Self {
        Self {
            run: Ordered::from_read(messages, end),
        }
    }

    /// Adds `message` at `tick`, which must not be before the last message.
    /// The header's end moves to `tick` if `tick` is past it.
    ///
    /// # Errors
    ///
    /// Returns [`OutOfOrderError`] if `tick` is before the last message; the
    /// message is not added.
    pub fn push(mut self, tick: Tick, message: impl Into<Ump>) -> Result<Self, OutOfOrderError> {
        self.run.push(tick, message.into())?;
        Ok(self)
    }

    /// Raises where the header ends, which is the tick of Start of Clip, to at least
    /// `start`, or to the tick of the last message if that is later. Leave time
    /// here if the receiver needs it to configure itself.
    #[must_use]
    pub fn with_start_of_clip(mut self, start: Tick) -> Self {
        self.run.end_at_least(start);
        self
    }

    /// Adds a Set Profile On message, which enables a MIDI-CI Profile for the
    /// clip, after the ones already at the start of the header (M2-116 section
    /// 6.2).
    ///
    /// It is written without a Delta Clockstamp, at tick 0, and is addressed to
    /// every device (its MUIDs are Broadcast).
    ///
    /// ```
    /// use tutti_midi_ci::{ProfileId, profile::{self as ci_profile, SetProfileOn}};
    /// use tutti_midi_file::clip::ConfigurationHeader;
    ///
    /// let on = SetProfileOn { target: ci_profile::Target::Group, profile: ProfileId::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap() };
    /// let header = ConfigurationHeader::new().profile_on(on);
    /// assert_eq!(header.profiles(), vec![on]);
    /// ```
    #[must_use]
    pub fn profile_on(mut self, request: SetProfileOn) -> Self {
        let leading = wire::leading_profile_len(self.run.events());
        let payload = request.encode();
        for (offset, packet) in payload.packets(MidiGroup::MIN).enumerate() {
            self.run.insert_at(leading + offset, Tick::new(0), packet);
        }
        self
    }

    /// Returns the Set Profile On messages at the start of the header, in
    /// order.
    ///
    /// A header holds only messages that can be read: a file whose Set Profile
    /// On cannot be read is refused when it is read, and
    /// [`profile_on`](Self::profile_on) writes only whole ones.
    #[must_use]
    pub fn profiles(&self) -> Vec<SetProfileOn> {
        wire::profiles(self.profile_messages().iter().map(|&(_, ump)| ump))
            .inspect(|request| {
                // A header holds only Set Profile On messages that read: a
                // read file's are checked by `check_header` when it is built,
                // and `profile_on` writes whole ones.
                debug_assert!(request.is_ok(), "a built header's profiles read");
            })
            .flatten()
            .collect()
    }

    /// Returns the Set Profile On messages as UMP packets, each with its tick;
    /// [`profiles`](Self::profiles) returns them decoded.
    #[must_use]
    pub fn profile_messages(&self) -> &[(Tick, Ump)] {
        let packets = self.run.events();
        &packets[..wire::leading_profile_len(packets)]
    }

    /// Returns every message in the header with its tick on the header's own
    /// timeline, in order.
    #[must_use]
    pub fn messages(&self) -> &[(Tick, Ump)] {
        self.run.events()
    }

    /// Returns the messages that configure a receiver, such as Bank Select and
    /// Program Change, in order.
    ///
    /// The Set Profile On messages ([`profile_messages`](Self::profile_messages))
    /// and the Set Tempo and Set Time Signature messages that define the clip's
    /// tempo ([`Clip::tempo_map`]) and meter ([`Clip::meter_map`], or
    /// [`Clip::invalid_time_signatures`]) are not included. A Set Tempo of 0
    /// defines no tempo, so it is included.
    pub fn setup_messages(&self) -> impl Iterator<Item = (Tick, Ump)> + '_ {
        let leading = self.profile_messages().len();
        self.messages()[leading..]
            .iter()
            .copied()
            .filter(|&(_, ump)| matches!(Statement::from(ump), Statement::Unused))
    }

    /// Returns the tick of Start of Clip on the header's own timeline: the last
    /// message's tick plus the delay before Start of Clip, or tick 0 for a
    /// header that asks for no time.
    #[must_use]
    pub fn start_of_clip(&self) -> Tick {
        self.run.end()
    }
}

/// The music of a Clip File: UMP packets in time order, each at a tick counted
/// from Start of Clip, and the tick at which the clip ends (M2-116 section 7).
///
/// Packets are stored as given, with no conversion between MIDI 1.0 and MIDI
/// 2.0 forms: a MIDI 1.0 Note On with velocity 0 stays as it is. Build one with
/// [`Sequence::new`], [`note`](Self::note) and [`push`](Self::push); they keep
/// the events in tick order and the end at or after the last event.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Sequence {
    run: Ordered<Ump>,
}

impl Sequence {
    /// Creates an empty sequence that ends at tick 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::clip::Sequence;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let sequence = Sequence::new()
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
            run: Ordered::from_read(events, end),
        }
    }

    /// Adds a note, a Note On at `start` and a Note Off at `end`, at `address`.
    /// A bare [`MidiChannel`](tutti_midi1::MidiChannel) converts to an address
    /// in the first Group.
    ///
    /// The Note Off has release velocity 64 ("unspecified"). If `end` is before
    /// `start` the note has no length. Notes can be added in any order, overlap
    /// or start together (a chord); events are kept in time order, and events
    /// at one tick stay in the order they were added.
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
        self.run.place(
            start,
            Message::midi1(
                address,
                tutti_midi1::channel_voice::Message::note_on(note, velocity),
            )
            .into(),
        );
        self.run.place(
            end.max(start),
            Message::midi1(
                address,
                tutti_midi1::channel_voice::Message::note_off(note, RELEASE_VELOCITY),
            )
            .into(),
        );
        self
    }

    /// Adds `message`, a [`Message`] or any [`Ump`], at `tick`, which must not
    /// be before the last event.
    ///
    /// Unlike [`note`](Self::note) it does not reorder events. The end of the
    /// clip moves to `tick` if `tick` is past it.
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
    /// use tutti_midi_file::clip::Sequence;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::{self, NoteNumber};
    /// use tutti_ump::Message;
    ///
    /// let on = Message::midi1(MidiChannel::MIN, channel_voice::Message::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap()));
    /// let sequence = Sequence::new().push(Tick::new(10), on)?;
    /// assert!(sequence.push(Tick::new(5), on).is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn push(mut self, tick: Tick, message: impl Into<Ump>) -> Result<Self, OutOfOrderError> {
        self.run.push(tick, message.into())?;
        Ok(self)
    }

    /// Raises where the clip ends (the End of Clip message) to at least `end`, or to the
    /// last event's tick if that is later.
    #[must_use]
    pub fn with_end_of_clip(mut self, end: Tick) -> Self {
        self.run.end_at_least(end);
        self
    }

    /// Returns the events in time order.
    #[must_use]
    pub fn events(&self) -> &[(Tick, Ump)] {
        self.run.events()
    }

    /// Returns the tick at which the clip ends, never before the last event.
    #[must_use]
    pub fn end_of_clip(&self) -> Tick {
        self.run.end()
    }

    /// Returns the sequence's notes, each a Note On with the Note Off that ends
    /// it, ordered by start tick, then Group, channel and note number. The
    /// pairing rules are those of [`Track::notes`](crate::smf::Track::notes).
    ///
    /// Each call walks the whole sequence and allocates.
    pub fn notes(&self) -> impl ExactSizeIterator<Item = PairedNote> {
        pair_notes(self.run.events().iter().copied())
    }
}

/// A sequence of the events, in tick order: a stable sort, so events at one
/// tick stay in the order given. Ends at the last of them.
impl FromIterator<(Tick, Ump)> for Sequence {
    fn from_iter<I: IntoIterator<Item = (Tick, Ump)>>(events: I) -> Self {
        let mut sequence = Sequence::new();
        sequence.extend(events);
        sequence
    }
}

/// Adds the events, then puts the sequence in tick order (a stable sort, so
/// events at one tick stay in the order added) and moves its end to the last
/// event's if that is past it.
impl Extend<(Tick, Ump)> for Sequence {
    fn extend<I: IntoIterator<Item = (Tick, Ump)>>(&mut self, events: I) {
        self.run.extend(events);
    }
}

/// A MIDI 2.0 Clip File held in memory (M2-116).
///
/// Create one with [`Clip::new`] or read one with [`Clip::from_bytes`], and
/// write it with [`Clip::to_bytes`]. Packets are kept exactly as stored:
/// reading a file and writing it again gives the same packets.
/// [`tempo_map`](Self::tempo_map) and [`meter_map`](Self::meter_map) are
/// derived from the file's Set Tempo and Set Time Signature messages, so they
/// never disagree with it.
///
/// ```
/// use tutti_midi_file::Tick;
/// use tutti_midi_file::clip::{Clip, ConfigurationHeader, Sequence};
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_ump::utility::TicksPerQuarterNote;
///
/// let sequence = Sequence::new()
///     .note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
/// let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
///
/// assert_eq!(Clip::from_bytes(&clip.to_bytes())?, clip);
/// assert_eq!(clip.end_of_clip(), Tick::new(96));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Clip {
    ticks_per_quarter: TicksPerQuarterNote,
    header: ConfigurationHeader,
    sequence: Sequence,
    tempo_map: Arc<TempoMap>,
    meter: MeterMap,
    refused: Vec<InvalidTimeSignature>,
}

/// Two Clip Files are equal when their division, header and sequence are; the
/// tempo map is derived from them.
impl PartialEq for Clip {
    fn eq(&self, other: &Self) -> bool {
        self.ticks_per_quarter == other.ticks_per_quarter
            && self.header == other.header
            && self.sequence == other.sequence
    }
}

impl Eq for Clip {}

impl Clip {
    /// Creates a Clip File from `header` and `sequence`, with
    /// `ticks_per_quarter` ticks per quarter note.
    ///
    /// # Errors
    ///
    /// Returns a [`BuildError`] if the messages break a rule of the format:
    ///
    /// - a multi-packet Flex Data message is interrupted or never ended (M2-104
    ///   section 7.5.2: only its own Continue packets and System Real Time
    ///   messages go between its Start and End; one that starts in the header
    ///   and ends in the sequence counts as never ended);
    /// - a message is one the format reserves for itself (a Utility message,
    ///   Start of Clip or End of Clip);
    /// - the header or sequence holds a MIDI-CI Property Exchange message
    ///   (sections 6.4 and 7.2);
    /// - the header has a second Set Tempo or Set Time Signature, or one that is
    ///   out of place or not at delta 0 (sections 6.1 to 6.1.2);
    /// - a gap is so long it needs more padding messages than can be written;
    /// - the Set Tempo messages cannot form a [`TempoMap`].
    ///
    /// A file read with [`from_bytes`](Self::from_bytes) is not held to the
    /// Flex Data interruption rule, because files in the wild interleave
    /// messages. The rule is checked on the header and on the sequence each by
    /// itself.
    #[must_use = "an Err means no file was built"]
    pub fn new(
        ticks_per_quarter: TicksPerQuarterNote,
        header: ConfigurationHeader,
        sequence: Sequence,
    ) -> Result<Self, BuildError> {
        for (part, messages) in [
            (Part::Header, header.messages()),
            (Part::Sequence, sequence.events()),
        ] {
            if let Some(at) = text_interrupted(messages) {
                return Err(BuildError::TextInterrupted { part, at });
            }
        }
        Self::build(ticks_per_quarter, header, sequence)
    }

    /// The file of `header` and `sequence`, held to the format's rules.
    fn build(
        ticks_per_quarter: TicksPerQuarterNote,
        header: ConfigurationHeader,
        sequence: Sequence,
    ) -> Result<Self, BuildError> {
        check_part(Part::Header, header.messages())?;
        wire::check_header(header.messages())?;
        check_part(Part::Sequence, sequence.events())?;
        if wire::restart_bytes(header.start_of_clip().max(sequence.end_of_clip()))
            > u64::from(u32::MAX)
        {
            return Err(BuildError::TooLarge(TooLargeError));
        }
        let tempo_map = tempo_map(ticks_per_quarter, &header, &sequence)?;
        let (meter, refused) = meter_of(stated(ticks_per_quarter, &header, &sequence));
        Ok(Self {
            ticks_per_quarter,
            header,
            sequence,
            tempo_map,
            meter,
            refused,
        })
    }

    /// Reads a Clip File from `bytes`.
    ///
    /// Padding (NOOP), JR Clock and JR Timestamp messages and Utility messages
    /// that M2-104 does not define are not kept as events. Any other packet,
    /// even one the specification does not define, is kept as its words so it
    /// writes back unchanged.
    ///
    /// # Errors
    ///
    /// [`ReadError::Parse`] for a malformed or cut-off file, naming the
    /// rule it broke and the word it was found at (a file that does not begin
    /// with the magic is [`ParseError::BadMagic`]), and
    /// [`ReadError::Build`] if the messages are not a file the
    /// constructor holds (a header whose Set Profile On does not read is
    /// [`ParseError::ProfileOn`] there, and the tempo messages must make a
    /// tempo map).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::clip::{Clip, ConfigurationHeader, Sequence};
    /// use tutti_ump::utility::TicksPerQuarterNote;
    ///
    /// let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), Sequence::new())?;
    /// assert_eq!(Clip::from_bytes(&clip.to_bytes())?, clip);
    /// assert!(Clip::from_bytes(b"MThd").is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ReadError> {
        let Some(body) = bytes.strip_prefix(&wire::CLIP_FILE_MAGIC) else {
            return Err(ReadError::Parse {
                word: 0,
                error: ParseError::BadMagic,
            });
        };
        let parsed = wire::parse(body)?;
        Ok(Self::build(
            parsed.ticks_per_quarter,
            ConfigurationHeader::from_read(parsed.header, parsed.header_end),
            Sequence::from_read(parsed.events, parsed.end),
        )?)
    }

    /// Returns the file as bytes.
    ///
    /// Reading them gives a file equal to this one, but the bytes can differ
    /// from the file this was read from, because the writer chooses how to
    /// encode the Delta Clockstamps (the tick gaps between messages). It cannot
    /// fail.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        wire::write(self.ticks_per_quarter, &self.header.run, &self.sequence.run)
    }

    /// Returns the number of ticks per quarter note, which a Clip File calls the
    /// DCTPQ (Delta Clockstamp Ticks Per Quarter Note).
    #[must_use]
    pub fn dctpq(&self) -> TicksPerQuarterNote {
        self.ticks_per_quarter
    }

    /// Returns the configuration header.
    #[must_use]
    pub fn header(&self) -> &ConfigurationHeader {
        &self.header
    }

    /// Returns the music: the sequence of timed messages.
    #[must_use]
    pub fn sequence(&self) -> &Sequence {
        &self.sequence
    }

    /// Returns the tempo map made from the Set Tempo messages: the header's,
    /// then the sequence's.
    ///
    /// It has 120 BPM until the first Set Tempo if the file does not set one at
    /// the start. The header's Set Tempo applies from the start of the
    /// sequence, and a Set Tempo at tick 0 of the sequence overrides it. If
    /// several fall on one tick the last one counts, and a Set Tempo of 0 does
    /// not change the map. The map describes the file; nothing in your program
    /// changes by reading it. Cloning the returned `Arc` is cheap.
    #[must_use]
    pub fn tempo_map(&self) -> &Arc<TempoMap> {
        &self.tempo_map
    }

    /// Returns the meter, the bar lengths implied by the Set Time Signature
    /// messages: 4/4 from the start unless the file sets another.
    ///
    /// The header's Set Time Signature counts from beat 0, and a message in the
    /// sequence at the start replaces it (as for [`tempo_map`](Self::tempo_map)).
    /// A change in the middle of a bar shortens that bar. A time signature that
    /// cannot be represented as a [`TimeSignature`](tutti_music::TimeSignature),
    /// including a denominator field of 0 (M2-104 section 7.5.4 reads it as
    /// non-standard), is not included; see
    /// [`invalid_time_signatures`](Self::invalid_time_signatures).
    #[must_use]
    pub fn meter_map(&self) -> &MeterMap {
        &self.meter
    }

    /// Returns the Set Time Signature messages that are not part of the
    /// [`meter_map`](Self::meter_map) because they cannot be represented, in
    /// order.
    #[must_use]
    pub fn invalid_time_signatures(&self) -> &[InvalidTimeSignature] {
        &self.refused
    }

    /// Returns the tick at which the clip ends: the sequence's end, or the last
    /// event if that is later.
    #[must_use]
    pub fn end_of_clip(&self) -> Tick {
        self.sequence.end_of_clip()
    }

    /// Returns the time in seconds from the start of the sequence to `tick`,
    /// following the [`tempo_map`](Self::tempo_map).
    ///
    /// The length of the clip is `clip.seconds_at(clip.end_of_clip())`.
    #[must_use]
    pub fn seconds_at(&self, tick: Tick) -> Seconds {
        self.tempo_map
            .seconds_at(tick.to_beats(self.ticks_per_quarter))
    }

    /// Returns the sequence as UMP packets with their positions in beats, in
    /// order. The header's messages are not included.
    ///
    /// Packets that M2-104 does not define (reserved message types, unknown
    /// statuses) are returned separately in [`Timeline::unknown`] rather than
    /// discarded.
    pub fn timeline(&self) -> Timeline {
        let tpq = self.ticks_per_quarter;
        let mut timeline = Timeline::default();
        for &(tick, ump) in self.sequence.events() {
            let beat = tick.to_beats(tpq);
            match ump.decode() {
                Ok(_) => timeline.packets.push((beat, ump)),
                Err(unknown) => timeline.unknown.push((beat, unknown)),
            }
        }
        timeline
    }
}

/// A Clip File's sequence as UMP packets with their positions in beats,
/// returned by [`Clip::timeline`].
#[derive(Clone, Debug, PartialEq, Default)]
#[must_use = "`unknown` lists the packets that are not played"]
#[non_exhaustive]
pub struct Timeline {
    /// The packets in time order, each with its beat.
    pub packets: Vec<(Beat, Ump)>,
    /// Packets that are not defined messages, each with its beat, in order.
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
            Ok(Message::Utility(_)) => RefusalError::Utility,
            Ok(Message::Stream(Stream::StartOfClip | Stream::EndOfClip)) => RefusalError::Structure,
            Ok(message) if wire::property_exchange(&message) => {
                return Err(ParseError::PropertyExchange.into());
            }
            _ => continue,
        };
        return Err(BuildError::Refused { part, refusal });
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
    sequence: &'a Sequence,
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
    sequence: &Sequence,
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

/// Where a Flex Data message is interrupted (M2-104 section 7.5.2: within a
/// Group, only Continue packets of the message and System Real Time messages
/// go between its Start and End): the tick of the first message of a Group
/// with a message open that is not one of those, or a Continue or End with no
/// message of its own open, or of the last event if a message is left open.
fn text_interrupted(events: &[(Tick, Ump)]) -> Option<Tick> {
    let mut open: HashMap<MidiGroup, (flex::Address, flex::Status)> = HashMap::new();
    for &(tick, ump) in events {
        let Some(group) = ump.group() else {
            continue;
        };
        match ump.decode() {
            Ok(Message::FlexData(_, data)) if data.text().is_some() => {
                let Some(packet) = data.text() else {
                    continue;
                };
                let (form, key) = (packet.form, (packet.address, packet.status));
                match (form, open.get(&group).copied()) {
                    (Form::Complete, None) => {}
                    (Form::Start, None) => {
                        open.insert(group, key);
                    }
                    (Form::Continue, Some(of)) if of == key => {}
                    (Form::End, Some(of)) if of == key => {
                        open.remove(&group);
                    }
                    _ => return Some(tick),
                }
            }
            Ok(Message::System(
                _,
                system::Message::RealTime(RealTime::TimingClock)
                | system::Message::RealTime(RealTime::Start)
                | system::Message::RealTime(RealTime::Continue)
                | system::Message::RealTime(RealTime::Stop)
                | system::Message::RealTime(RealTime::ActiveSensing)
                | system::Message::RealTime(RealTime::Reset),
            )) => {}
            _ if open.contains_key(&group) => return Some(tick),
            _ => {}
        }
    }
    if open.is_empty() {
        None
    } else {
        events.last().map(|&(tick, _)| tick)
    }
}
