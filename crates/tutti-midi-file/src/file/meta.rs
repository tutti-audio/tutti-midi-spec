use tutti_midi_derive::WireEnum;
use tutti_ump::{ManufacturerId, MidiChannel};
use tutti_units::{Bpm, Seconds};

#[cfg(doc)]
use super::{Lead, Track};
use super::{MalformedMeta, MicrosPerQuarter, OtherMetaKind};

/// What a text meta event says (SMF 1.0 section 3.3 types `01` to `09`). The
/// copyright notice (`02`) and the Track Name (`03`) are the fields of a
/// [`Track`], not events.
///
/// The discriminants are the meta event type bytes, [`get`](Self::get) and
/// [`new`](Self::new).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum TextKind {
    /// `01`: any text.
    #[wire(0x01)]
    Text,
    /// `04`: the instrument a track is for.
    #[wire(0x04)]
    InstrumentName,
    /// `05`: a lyric syllable.
    #[wire(0x05)]
    Lyric,
    /// `06`: a marker, such as a rehearsal letter or a section name.
    #[wire(0x06)]
    Marker,
    /// `07`: a cue point.
    #[wire(0x07)]
    CuePoint,
    /// `08`: a program (patch) name.
    #[wire(0x08)]
    ProgramName,
    /// `09`: a device (port) name.
    #[wire(0x09)]
    DeviceName,
}

/// A meta event of a Standard MIDI File (SMF 1.0 section 3.3), minus the End
/// of Track, which is a [`Track`]'s `end`, and the four that open a track
/// (Sequence Number, copyright notice, Track Name, SMPTE Offset), which are a
/// track's [`Lead`] fields.
///
/// Text is kept as bytes: the specification does not say which encoding it is
/// in, and a file must write back what it read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Meta {
    /// A text event.
    Text {
        /// Which of them.
        kind: TextKind,
        /// The text, as the file stores it.
        bytes: Box<[u8]>,
    },
    /// `51`: Set Tempo, microseconds per quarter note. The 24-bit wire value
    /// (a zero, no valid tempo, is kept to be written back). [`Meta::tempo`]
    /// and [`Meta::bpm`] cross to a [`Bpm`].
    Tempo {
        /// Microseconds per quarter note.
        micros_per_quarter: MicrosPerQuarter,
        /// The data past the three bytes this reads: empty unless the file
        /// has a longer event (SMF 1.0 section 3.3: a program ignores
        /// everything past what it knows). Kept so the file writes
        /// back as it was.
        extra: Box<[u8]>,
    },
    /// `58`: Time Signature, as the wire states it.
    TimeSignature {
        /// The numerator.
        numerator: u8,
        /// The denominator as a power of two: 2 is a quarter, 3 an eighth.
        denominator_power: u8,
        /// MIDI clocks in a metronome click.
        clocks_per_click: u8,
        /// Notated 32nd notes in a MIDI quarter note (24 clocks): 8 usually.
        thirty_seconds_per_quarter: u8,
        /// The data past the four bytes this reads, as `extra` of
        /// [`Tempo`](Self::Tempo). A longer Time Signature is real: compound
        /// signatures extend the event at its end (`FF 58 06 ...`, SMF 1.0
        /// section 3.3).
        extra: Box<[u8]>,
    },
    /// `59`: Key Signature.
    KeySignature {
        /// Sharps if positive, flats if negative. The byte is kept as read, so a
        /// value outside `-7..=7` (SMF 1.0 section 3.3) survives a round trip.
        sharps: i8,
        /// Whether the key is minor.
        minor: bool,
        /// The data past the two bytes this reads, as `extra` of
        /// [`Tempo`](Self::Tempo).
        extra: Box<[u8]>,
    },
    /// `20`: MIDI Channel Prefix, `FF 20 01 cc`: the channel of the SysEx and
    /// meta events that follow, until the next channel message or prefix
    /// ([`Track::events_with_channel`]).
    ChannelPrefix {
        /// The channel, `0..=15`.
        channel: MidiChannel,
        /// The data past the byte this reads, as `extra` of
        /// [`Tempo`](Self::Tempo).
        extra: Box<[u8]>,
    },
    /// `7F`: Sequencer-Specific, `FF 7F len data`: the data starts with a
    /// manufacturer id of one byte or, after a `00`, of three.
    SequencerSpecific {
        /// The id the data starts with.
        manufacturer: ManufacturerId,
        /// The data after the id.
        data: Box<[u8]>,
    },
    /// Any other meta event (port `21`, an unregistered type): its type byte
    /// and its data.
    Other {
        /// The type byte: never one of the typed variants', so a write and a
        /// read give the same event.
        kind: OtherMetaKind,
        /// The data, without its length.
        data: Box<[u8]>,
    },
    /// A meta event of a typed kind whose data the kind does not define, kept
    /// as the file has it ([`MalformedMeta`]).
    Malformed(MalformedMeta),
}

/// Microseconds in a second: a Set Tempo is microseconds per quarter note.
pub(crate) const MICROS_PER_SECOND: f64 = 1_000_000.0;

impl Meta {
    /// A Set Tempo for `bpm`, rounded to the wire's microsecond, or `None`
    /// when the rounded microseconds per quarter is outside `1..=16_777_215`:
    /// the wire holds 24 bits (SMF 1.0 section 3.3) and its zero means no
    /// valid tempo. That is a tempo above about 120 million BPM or below about 3.6.
    #[must_use]
    pub fn tempo(bpm: Bpm) -> Option<Self> {
        let micros = (bpm.to_beat_period().get() * MICROS_PER_SECOND).round();
        // `as` saturates, and a value past the field fails `new` below.
        let micros = MicrosPerQuarter::new(micros as u32).filter(|m| m.get() != 0)?;
        Some(Self::Tempo {
            micros_per_quarter: micros,
            extra: Box::default(),
        })
    }

    /// The tempo of a Set Tempo, `None` for any other event and for a zero
    /// (no valid tempo).
    pub fn bpm(&self) -> Option<Bpm> {
        match self {
            Self::Tempo {
                micros_per_quarter, ..
            } if micros_per_quarter.get() != 0 => Bpm::from_beat_period(Seconds::new(
                f64::from(micros_per_quarter.get()) / MICROS_PER_SECOND,
            )),
            _ => None,
        }
    }

    /// A text event of `kind`.
    pub fn text(kind: TextKind, text: &str) -> Self {
        Self::Text {
            kind,
            bytes: text.as_bytes().into(),
        }
    }

    /// The ASCII characters of a text event: the bytes with the top bit clear.
    /// SMF 1.0 section 3.3: text is printable ASCII for interchange, other
    /// codes using the high bit are for programs on one computer, and a
    /// program on a computer without non-ASCII characters ignores them. The
    /// event keeps its bytes whatever this view leaves out. `None` for an event
    /// that is not text.
    pub fn ascii_text(&self) -> Option<String> {
        match self {
            Self::Text { bytes, .. } => Some(
                bytes
                    .iter()
                    .filter(|b| b.is_ascii())
                    .map(|&b| char::from(b))
                    .collect(),
            ),
            _ => None,
        }
    }

    /// A MIDI Channel Prefix event for `channel`.
    pub fn channel_prefix(channel: MidiChannel) -> Self {
        Self::ChannelPrefix {
            channel,
            extra: Box::default(),
        }
    }
}

#[cfg(test)]
mod tests;
