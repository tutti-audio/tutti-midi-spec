use alloc::sync::Arc;
use alloc::vec::Vec;

use tutti_music::MeterMap;
use tutti_tempo::TempoMap;
use tutti_ump::flex;
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_units::Seconds;

use super::{
    BuildError, ConfigurationHeader, ParseError, Part, ReadError, SequenceData, Timeline,
    check_part, stated, tempo_map, wire,
};
use crate::Tick;
use crate::smf::meta::InvalidTimeSignature;
use crate::smf::meter_of;

/// A MIDI 2.0 Clip File kept in memory (M2-116).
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
/// use tutti_midi_file::Clip;
/// use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_ump::utility::TicksPerQuarterNote;
///
/// let sequence = SequenceData::new()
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
    sequence: SequenceData,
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
    /// A file read with [`from_bytes`](Self::from_bytes) is not bound by the
    /// Flex Data interruption rule, because files in the wild interleave
    /// messages. The rule is checked on the header and on the sequence each by
    /// itself.
    #[must_use = "an Err means no file was built"]
    pub fn new(
        ticks_per_quarter: TicksPerQuarterNote,
        header: ConfigurationHeader,
        sequence: SequenceData,
    ) -> Result<Self, BuildError> {
        for (part, messages) in [
            (Part::ConfigurationHeader, header.messages()),
            (Part::SequenceData, sequence.events()),
        ] {
            let umps = messages.iter().map(|&(_, ump)| ump);
            if let Some(at) = flex::find_text_interruption(umps).map(|index| messages[index].0) {
                return Err(BuildError::TextInterrupted { part, tick: at });
            }
        }
        Self::build(ticks_per_quarter, header, sequence)
    }

    /// The file of `header` and `sequence`, bound by the format's rules.
    fn build(
        ticks_per_quarter: TicksPerQuarterNote,
        header: ConfigurationHeader,
        sequence: SequenceData,
    ) -> Result<Self, BuildError> {
        check_part(Part::ConfigurationHeader, header.messages())?;
        wire::check_header(header.messages())?;
        check_part(Part::SequenceData, sequence.events())?;
        if wire::restart_bytes(header.start_of_clip().max(sequence.end_of_clip()))
            > u64::from(u32::MAX)
        {
            return Err(BuildError::TooLarge);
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
    /// with the magic is [`ParseError::FileHeader`]), and
    /// [`ReadError::Build`] if the messages are not a file the
    /// constructor holds (a header whose Set Profile On does not read is
    /// [`ParseError::SetProfileOn`] there, and the tempo messages must make a
    /// tempo map).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Clip;
    /// use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// use tutti_ump::utility::TicksPerQuarterNote;
    ///
    /// let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), SequenceData::new())?;
    /// assert_eq!(Clip::from_bytes(&clip.to_bytes())?, clip);
    /// assert!(Clip::from_bytes(b"MThd").is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ReadError> {
        let Some(body) = bytes.strip_prefix(&wire::CLIP_FILE_MAGIC) else {
            return Err(ReadError::Parse {
                word: 0,
                error: ParseError::FileHeader,
            });
        };
        let parsed = wire::parse(body)?;
        Ok(Self::build(
            parsed.ticks_per_quarter,
            ConfigurationHeader::from_read(parsed.header, parsed.header_end),
            SequenceData::from_read(parsed.events, parsed.end),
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
        wire::write(
            self.ticks_per_quarter,
            &self.header.ordered,
            &self.sequence.ordered,
        )
    }

    /// Returns the number of ticks per quarter note, which a Clip File calls the
    /// DCTPQ (Delta Clockstamp Ticks Per Quarter Note).
    #[must_use]
    pub fn dctpq(&self) -> TicksPerQuarterNote {
        self.ticks_per_quarter
    }

    /// Returns the configuration header.
    #[must_use]
    pub fn configuration_header(&self) -> &ConfigurationHeader {
        &self.header
    }

    /// Returns the music: the sequence of timed messages.
    #[must_use]
    pub fn sequence_data(&self) -> &SequenceData {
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
