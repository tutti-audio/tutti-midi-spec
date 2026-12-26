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

/// A MIDI 2.0 Clip File (`.midi2`) kept in memory (M2-116).
///
/// Make one with [`Clip::new`] or read one with [`Clip::from_bytes`], and write it with
/// [`Clip::to_bytes`].
///
/// Packets are kept as stored, so reading and writing again gives the same packets. The
/// [tempo](Self::tempo_map) and [meter](Self::meter_map) come from the file's own messages, so they
/// never disagree with it.
///
/// # Examples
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
    /// Creates a Clip File from a header and the music.
    ///
    /// `ticks_per_quarter` is the DCTPQ, the number of ticks in a quarter note.
    ///
    /// # Errors
    ///
    /// Returns a [`BuildError`] if the messages break a rule of the format:
    ///
    /// - a text of several packets (Flex Data) is interrupted or never ended (M2-104 section
    ///   7.5.2), each of header and sequence checked by itself;
    /// - a message is the file's own (Utility, Start of Clip, End of Clip);
    /// - there is a MIDI-CI Property Exchange message (sections 6.4 and 7.2);
    /// - the header has a second Set Tempo or Set Time Signature, or one out of place (sections 6.1
    ///   to 6.1.2);
    /// - a gap needs more padding messages than can be written;
    /// - the tempo messages make no [`TempoMap`].
    ///
    /// A file read with [`from_bytes`](Self::from_bytes) is not bound by the Flex Data rule, since
    /// real files interleave messages.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert_eq!(clip.dctpq().get(), 96);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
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

    /// Reads a Clip File from bytes.
    ///
    /// Padding (NOOP), JR Clock, JR Timestamp and undefined Utility messages are not kept as
    /// events. Any other packet is kept as its words, defined or not, so it writes back unchanged.
    ///
    /// # Errors
    ///
    /// - [`ReadError::Parse`] for a malformed or cut-off file, with the rule broken and the word
    ///   where. A file without the `SMF2CLIP` start is [`ParseError::FileHeader`].
    /// - [`ReadError::Build`] if the messages are not a file [`new`](Self::new) accepts. A header
    ///   Set Profile On that cannot be read is [`ParseError::SetProfileOn`].
    ///
    /// # Examples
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

    /// Returns the file as bytes, ready to store.
    ///
    /// Reading them gives an equal file. The bytes may differ from the file read, as the writer
    /// packs the gaps between messages (Delta Clockstamps) its own way. This cannot fail.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert!(clip.to_bytes().starts_with(b"SMF2CLIP"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        wire::write(
            self.ticks_per_quarter,
            &self.header.ordered,
            &self.sequence.ordered,
        )
    }

    /// Returns the number of ticks in a quarter note, the DCTPQ.
    ///
    /// The name stands for Delta Clockstamp Ticks Per Quarter Note.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert_eq!(clip.dctpq().get(), 96);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn dctpq(&self) -> TicksPerQuarterNote {
        self.ticks_per_quarter
    }

    /// Returns the header that sets up the instrument.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert!(clip.configuration_header().messages().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn configuration_header(&self) -> &ConfigurationHeader {
        &self.header
    }

    /// Returns the music.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert_eq!(clip.sequence_data().notes().count(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn sequence_data(&self) -> &SequenceData {
        &self.sequence
    }

    /// Returns the tempo map made from the Set Tempo messages.
    ///
    /// It is 120 beats per minute until the first one, if the file sets none at the start. The
    /// header's applies from the start, and one at tick 0 of the music replaces it. Of several on
    /// one tick the last counts, and a 0 changes nothing.
    ///
    /// Reading this changes nothing in your program. Cloning the returned `Arc` is cheap.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Beat;
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert_eq!(clip.tempo_map().tempo_at(Beat::new(0.0)).get(), 120.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn tempo_map(&self) -> &Arc<TempoMap> {
        &self.tempo_map
    }

    /// Returns the meter: how many beats make a bar, from where.
    ///
    /// It is 4/4 from the start unless the file says otherwise. The header's time signature counts
    /// from beat 0, and one at the start of the music replaces it. A change in the middle of a bar
    /// shortens that bar.
    ///
    /// A time signature that cannot be used is left out, including a denominator field of 0 (M2-104
    /// section 7.5.4); see [`invalid_time_signatures`](Self::invalid_time_signatures).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Beat;
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert_eq!(clip.meter_map().signature_at(Beat::new(0.0)).beats_per_bar().get(), 4);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn meter_map(&self) -> &MeterMap {
        &self.meter
    }

    /// Returns the time signatures left out of the meter, in order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert!(clip.invalid_time_signatures().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn invalid_time_signatures(&self) -> &[InvalidTimeSignature] {
        &self.refused
    }

    /// Returns the tick where the clip ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert_eq!(clip.end_of_clip(), Tick::new(96));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn end_of_clip(&self) -> Tick {
        self.sequence.end_of_clip()
    }

    /// Returns the seconds from the start of the music to `tick`, at the clip's tempo.
    ///
    /// The clip's length is `clip.seconds_at(clip.end_of_clip())`.
    ///
    /// # Examples
    ///
    /// One quarter note at 120 beats per minute is half a second:
    ///
    /// ```
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// assert_eq!(clip.seconds_at(clip.end_of_clip()).get(), 0.5);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn seconds_at(&self, tick: Tick) -> Seconds {
        self.tempo_map
            .seconds_at(tick.to_beats(self.ticks_per_quarter))
    }

    /// Returns the music as packets with their positions in beats, in order.
    ///
    /// The header's messages are not included. Packets M2-104 does not define are in
    /// [`Timeline::unknown`] rather than dropped.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_file::{Clip, Tick};
    /// # use tutti_midi_file::clip::{ConfigurationHeader, SequenceData};
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # use tutti_ump::utility::TicksPerQuarterNote;
    /// # // One quarter note of middle C at 96 ticks per quarter note.
    /// # let sequence = SequenceData::new().note(Tick::new(0), Tick::new(96), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let clip = Clip::new(TicksPerQuarterNote::new(96).unwrap(), ConfigurationHeader::new(), sequence)?;
    /// let timeline = clip.timeline();
    /// assert_eq!(timeline.packets[1].0.get(), 1.0);
    /// assert!(timeline.unknown.is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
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
