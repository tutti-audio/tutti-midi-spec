//! Meta events: facts about a song that are not sent to an instrument (SMF 1.0 section 3.3).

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

/// What a text in a file is: a lyric, a marker, an instrument name and so on.
///
/// The copyright notice and Track Name are texts in a file too, but this crate keeps them as fields
/// of the file and the [`Track`].
///
/// The values are the meta event type bytes (SMF 1.0 section 3.3, types 1 to 9).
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

/// A text in a track: its kind and its bytes.
///
/// SMF 1.0 section 3.3, types `01` to `09`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextEvent {
    /// The kind of text.
    pub text_type: TextType,
    /// The text as the file stores it; no encoding is specified.
    pub bytes: Box<[u8]>,
}

/// A tempo change, stored as the length of a quarter note.
///
/// Make one from beats per minute with [`Event::tempo`]; read it back with
/// [`MicrosecondsPerQuarterNote::bpm`]. A value of zero is no tempo but is kept, so the file writes
/// back unchanged.
///
/// SMF 1.0 section 3.3, `FF 51 03 tttttt` Set Tempo.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetTempo {
    /// Microseconds in a quarter note; 500,000 is 120 beats per minute.
    pub microseconds_per_quarter_note: MicrosecondsPerQuarterNote,
    /// Bytes after the three this crate interprets. SMF 1.0 section 3.3 says
    /// programs ignore them; they are kept so the file writes back unchanged.
    pub extra: Box<[u8]>,
}

/// A time signature, such as 3/4 or 6/8, as the file states it.
///
/// SMF 1.0 section 3.3, `FF 58 04 nn dd cc bb` Time Signature.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TimeSignature {
    /// The top number: beats in a bar.
    pub numerator: u8,
    /// The bottom number as a power of two: 2 means a quarter note, 3 an eighth.
    pub denominator_power: u8,
    /// How many MIDI clocks pass between metronome clicks; there are 24 to a quarter note.
    pub midi_clocks_per_metronome_click: u8,
    /// How many written 32nd notes make one MIDI quarter note, usually 8.
    pub thirty_second_notes_per_midi_quarter_note: u8,
    /// Bytes after the four this crate interprets, as `extra` of [`SetTempo`].
    /// A longer Time Signature occurs: compound signatures extend the event at
    /// its end (`FF 58 06 ...`, SMF 1.0 section 3.3).
    pub extra: Box<[u8]>,
}

/// A key signature, such as D major (two sharps).
///
/// SMF 1.0 section 3.3, `FF 59 02 sf mi` Key Signature.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeySignature {
    /// Sharps if positive, flats if negative.
    ///
    /// The valid range is -7 to 7, but any value read is kept so it writes back unchanged.
    pub sharps_flats: i8,
    /// Whether the key is minor.
    pub minor: bool,
    /// Bytes after the two this crate interprets, as `extra` of [`SetTempo`].
    pub extra: Box<[u8]>,
}

/// Says which channel the following meta and System Exclusive events are about.
///
/// It lasts until the next channel message or prefix ([`Track::events_with_channel`]).
///
/// SMF 1.0 section 3.3, `FF 20 01 cc` MIDI Channel Prefix.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MidiChannelPrefix {
    /// The channel.
    pub channel: MidiChannel,
    /// Bytes after the one this crate interprets, as `extra` of [`SetTempo`].
    pub extra: Box<[u8]>,
}

/// Private data of one maker's software.
///
/// The data starts with the maker's id, of one byte, or three after a `00`.
///
/// SMF 1.0 section 3.3, `FF 7F len data` Sequencer Specific Meta-Event.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SequencerSpecific {
    /// The id the data starts with.
    pub manufacturer: ManufacturerId,
    /// The data after the id.
    pub data: Box<[u8]>,
}

/// A meta event of a type with no variant of its own, such as MIDI Port (`21`).
///
/// SMF 1.0 section 3.3 has a reader skip a meta event it does not know; this crate keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unknown {
    /// The type byte. It is never one that has its own variant.
    pub event_type: Type,
    /// The data, without its length.
    pub data: Box<[u8]>,
}

/// A meta event: a fact in a track that is not a MIDI message.
///
/// Tempo, time signature, key and lyrics are meta events (SMF 1.0 section 3.3).
///
/// Not every one is here. The End of Track is the track's [`end_of_track`](Track::end_of_track).
/// The items that open a track are fields of the track and file ([`Opening`]).
///
/// # Examples
///
/// ```
/// use tutti_midi_file::smf::meta;
/// use tutti_units::Bpm;
///
/// let Some(meta::Event::SetTempo(tempo)) = meta::Event::tempo(Bpm::new(120.0).unwrap()) else {
///     panic!("120 beats per minute fits");
/// };
/// assert_eq!(tempo.microseconds_per_quarter_note.get(), 500_000);
/// ```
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
    /// A known type with data that makes no sense for it, kept as it is ([`Malformed`]).
    Malformed(Malformed),
}

/// Microseconds in a second: a Set Tempo is microseconds per quarter note.
pub(crate) const MICROS_PER_SECOND: f64 = 1_000_000.0;

impl Event {
    /// Creates a tempo change from beats per minute.
    ///
    /// The file stores whole microseconds per quarter note, so the tempo is rounded to that.
    /// Returns `None` if it does not fit the 24-bit field: below about 3.6 or above about 120
    /// million beats per minute.
    ///
    /// # Examples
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

    /// Creates a text event holding `text` as UTF-8.
    ///
    /// # Examples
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

    /// Returns the ASCII characters of a text's bytes, dropping the rest.
    ///
    /// SMF 1.0 section 3.3 recommends ASCII for text passed between programs. The event itself
    /// keeps every byte.
    ///
    /// # Examples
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
