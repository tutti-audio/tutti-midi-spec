//! The meta events of a Standard MIDI File (SMF 1.0 section 3.3, "Meta-Events"):
//! the [`Event`] enum and the types of its variants and fields.

use alloc::boxed::Box;
use alloc::string::String;
use tutti_midi_derive::WireEnum;
use tutti_midi1::MidiChannel;
use tutti_midi1::sysex::ManufacturerId;
use tutti_units::{Bpm, Real};

pub use super::meta_kind::{Malformed, MicrosecondsPerQuarterNote, SmpteOffset, Type};
pub use super::meter::InvalidTimeSignature;
pub use super::opening::Opening;
#[cfg(doc)]
use super::track::Track;

/// The kind of a text meta event: general text, instrument name, lyric,
/// marker, cue point, program name or device name (SMF 1.0 section 3.3, types 1
/// to 9).
///
/// The copyright notice and Track Name are also text events in a file, but this
/// crate stores them as fields of the file and track ([`Track`]).
///
/// The discriminants are the meta event type bytes, [`get`](Self::get) and
/// [`new`](Self::new).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum TextType {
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

/// A text meta event (SMF 1.0 section 3.3, types `01` to `09`): its kind and
/// its bytes as the file stores them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextEvent {
    /// The kind of text.
    pub text_type: TextType,
    /// The text, as the file stores it.
    pub bytes: Box<[u8]>,
}

/// Set Tempo (type `51`): the length of a quarter note in microseconds.
///
/// Zero is not a usable tempo but is kept so a file writes back unchanged.
/// Convert to and from beats per minute with [`Event::tempo`] and
/// [`MicrosecondsPerQuarterNote::bpm`].
///
/// SMF 1.0 section 3.3, `FF 51 03 tttttt` Set Tempo.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetTempo {
    /// Microseconds per quarter note.
    pub microseconds_per_quarter_note: MicrosecondsPerQuarterNote,
    /// Bytes after the three this crate interprets. SMF 1.0 section 3.3 says
    /// programs ignore them; they are kept so the file writes back unchanged.
    pub extra: Box<[u8]>,
}

/// Time Signature (type `58`) as the file states it.
///
/// SMF 1.0 section 3.3, `FF 58 04 nn dd cc bb` Time Signature.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TimeSignature {
    /// The numerator.
    pub numerator: u8,
    /// The denominator, stored as a power of two (2 is a quarter note, 3 an
    /// eighth note).
    pub denominator_power: u8,
    /// The number of MIDI clocks in a metronome click.
    pub midi_clocks_per_metronome_click: u8,
    /// The number of notated 32nd notes in a MIDI quarter note (24 MIDI
    /// clocks), usually 8.
    pub thirty_second_notes_per_midi_quarter_note: u8,
    /// Bytes after the four this crate interprets, as `extra` of [`SetTempo`].
    /// A longer Time Signature occurs: compound signatures extend the event at
    /// its end (`FF 58 06 ...`, SMF 1.0 section 3.3).
    pub extra: Box<[u8]>,
}

/// Key Signature (type `59`).
///
/// SMF 1.0 section 3.3, `FF 59 02 sf mi` Key Signature.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeySignature {
    /// The number of sharps (positive) or flats (negative). The valid range is
    /// -7 to 7, but any value read from a file is kept so it writes back
    /// unchanged.
    pub sharps_flats: i8,
    /// Whether the key is minor.
    pub minor: bool,
    /// Bytes after the two this crate interprets, as `extra` of [`SetTempo`].
    pub extra: Box<[u8]>,
}

/// MIDI Channel Prefix (type `20`, `FF 20 01 cc`): the channel of the System
/// Exclusive and meta events that follow it, until the next channel message or
/// prefix ([`Track::events_with_channel`]).
///
/// SMF 1.0 section 3.3, `FF 20 01 cc` MIDI Channel Prefix.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MidiChannelPrefix {
    /// The channel.
    pub channel: MidiChannel,
    /// Bytes after the one this crate interprets, as `extra` of [`SetTempo`].
    pub extra: Box<[u8]>,
}

/// Sequencer-Specific meta event (type `7F`, `FF 7F len data`): data for one
/// manufacturer's software. The data starts with a manufacturer id of one byte
/// or, after a `00`, of three.
///
/// SMF 1.0 section 3.3, `FF 7F len data` Sequencer Specific Meta-Event.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SequencerSpecific {
    /// The id the data starts with.
    pub manufacturer: ManufacturerId,
    /// The data after the id.
    pub data: Box<[u8]>,
}

/// A meta event of a type this crate has no named variant for (for example
/// MIDI Port `21`, or an unregistered type): its type byte and its data.
///
/// SMF 1.0 section 3.3 has a reader skip a meta event of a type it does not know.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unknown {
    /// The type byte. It is never one that has a named variant, so a write
    /// and a read give the same event.
    pub event_type: Type,
    /// The data, without its length.
    pub data: Box<[u8]>,
}

/// A meta event: information in a track that is not a MIDI message, such as
/// tempo, time signature or text (SMF 1.0 section 3.3).
///
/// The End of Track event is the track's [`end_of_track`](Track::end_of_track), and the events
/// that must open a track (Sequence Number, copyright notice, Track Name, SMPTE
/// Offset) are fields of the track and file ([`Opening`]), so they are not `Event`
/// values. Text is kept as bytes because the specification names no encoding.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A text event.
    Text(TextEvent),
    /// Set Tempo (`51`).
    SetTempo(SetTempo),
    /// Time Signature (`58`).
    TimeSignature(TimeSignature),
    /// Key Signature (`59`).
    KeySignature(KeySignature),
    /// MIDI Channel Prefix (`20`).
    MidiChannelPrefix(MidiChannelPrefix),
    /// Sequencer-Specific (`7F`).
    SequencerSpecific(SequencerSpecific),
    /// A meta event of any other type.
    Unknown(Unknown),
    /// A meta event of a typed kind whose data the kind does not define, kept
    /// as the file has it ([`Malformed`]).
    Malformed(Malformed),
}

/// Microseconds in a second: a Set Tempo is microseconds per quarter note.
pub(crate) const MICROS_PER_SECOND: f64 = 1_000_000.0;

impl Event {
    /// Returns a Set Tempo event for `bpm`, rounded to a whole number of
    /// microseconds per quarter note, or `None` if the result does not fit the
    /// 24-bit field (1 to 16,777,215): below about 3.6 BPM or above about 120
    /// million BPM.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::meta;
    /// use tutti_units::Bpm;
    ///
    /// assert!(meta::Event::tempo(Bpm::new(120.0).unwrap()).is_some());
    /// assert!(meta::Event::tempo(Bpm::new(1.0).unwrap()).is_none());
    /// ```
    #[must_use]
    pub fn tempo(bpm: Bpm) -> Option<Self> {
        let micros = Real::round(bpm.to_beat_period().get() * MICROS_PER_SECOND);
        // `as` saturates, and a value past the field fails `new` below.
        let micros = MicrosecondsPerQuarterNote::new(micros as u32).filter(|m| m.get() != 0)?;
        Some(Self::SetTempo(SetTempo {
            microseconds_per_quarter_note: micros,
            extra: Box::default(),
        }))
    }

    /// Creates a text event of `text_type` holding `text` as UTF-8.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::meta;
    /// use tutti_midi_file::smf::meta::TextType;
    ///
    /// let _marker = meta::Event::text(TextType::Marker, "Chorus");
    /// ```
    #[must_use]
    pub fn text(text_type: TextType, text: &str) -> Self {
        Self::Text(TextEvent {
            text_type,
            bytes: text.as_bytes().into(),
        })
    }

    /// Returns the characters of `bytes` that are ASCII, dropping bytes with
    /// the top bit set.
    ///
    /// SMF 1.0 section 3.3 recommends ASCII for text exchanged between
    /// programs. The event itself keeps all its bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::meta;
    ///
    /// assert_eq!(meta::Event::ascii_text(b"Caf\xE9"), "Caf");
    /// ```
    #[must_use]
    pub fn ascii_text(bytes: &[u8]) -> String {
        bytes
            .iter()
            .filter(|b| b.is_ascii())
            .map(|&b| char::from(b))
            .collect()
    }

    /// Creates a MIDI Channel Prefix event for `channel`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::meta;
    /// use tutti_midi1::MidiChannel;
    ///
    /// let _prefix = meta::Event::midi_channel_prefix(MidiChannel::MIN);
    /// ```
    #[must_use]
    pub fn midi_channel_prefix(channel: MidiChannel) -> Self {
        Self::MidiChannelPrefix(MidiChannelPrefix {
            channel,
            extra: Box::default(),
        })
    }
}

#[cfg(test)]
mod tests;
