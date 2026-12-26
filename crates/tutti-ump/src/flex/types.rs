//! The Flex Data values (M2-104 section 7.5): the wire's integers and enums of
//! Set Tempo, Time Signature, SetMetronome, Key Signature, Chord Name and the text
//! Statuses. [`Message`](crate::Message) holds a [`Data`]; the writer and the
//! reader of the text sit above both.

use crate::flex;
use core::num::NonZeroU8;

use tutti_units::Unit;

use tutti_music::{NoteValue, TimeSignature};

use crate::Form;
use crate::flex::{BarAccents, SetTempo};
use crate::reserved::MaybeReserved;
use crate::reserved::Reserved;
use tutti_midi1::MidiChannel;
use tutti_midi1::data_types::U4;
use tutti_midi1::system;

/// Where a Flex Data message goes: one channel, or a whole group.
///
/// A *group* is one of 16 separate streams on a connection, and each has 16 *channels*, usually
/// one per instrument. The group itself is in the packet.
///
/// M2-104 Table 10.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::Address;
/// use tutti_ump::midi1::MidiChannel;
///
/// let first_channel = Address::Channel(MidiChannel::MIN);
/// assert_ne!(first_channel, Address::Group);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Address {
    /// One channel of the packet's group.
    Channel(MidiChannel),
    /// The whole group.
    Group,
    /// An address the specification reserves (2 or 3), as read.
    Reserved(Reserved),
}

/// A note's letter, `A` to `G`.
///
/// On the wire `A` is 1 and `G` is 7. A 0 means no note where a message allows that, and 8 to
/// 15 are reserved.
///
/// M2-104 sections 7.5.7 and 7.5.8.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::Note;
///
/// assert_eq!(Note::try_from(3), Ok(Note::C));
/// assert_eq!(u8::from(Note::G), 7);
/// assert!(Note::try_from(8).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Note {
    /// The note A.
    A = 1,
    /// The note B.
    B = 2,
    /// The note C.
    C = 3,
    /// The note D.
    D = 4,
    /// The note E.
    E = 5,
    /// The note F.
    F = 6,
    /// The note G.
    G = 7,
}

impl TryFrom<u8> for Note {
    type Error = Reserved;

    /// The letter a field value names (`1` to `7`), or the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            1 => Ok(Self::A),
            2 => Ok(Self::B),
            3 => Ok(Self::C),
            4 => Ok(Self::D),
            5 => Ok(Self::E),
            6 => Ok(Self::F),
            7 => Ok(Self::G),
            n => Err(Reserved::from_wire(n)),
        }
    }
}

impl From<Note> for u8 {
    fn from(value: Note) -> u8 {
        value as u8
    }
}

/// The content of one Flex Data packet.
///
/// A text message is several packets; join them with a
/// [`TextAssembler`](crate::flex::TextAssembler).
///
/// M2-104 Table 11 sorts Flex Data messages into *Status Banks*, one per variant.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::{Data, SetTempo, Setup};
/// use tutti_ump::{Group, Message, Ump};
///
/// // 120 beats per minute.
/// let tempo = Data::Setup(Setup::SetTempo(SetTempo::new(50_000_000)));
/// let message = Message::FlexData(Group::MIN, tempo);
/// assert_eq!(Ump::from(message).decode(), Ok(message));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Data {
    /// A setting of the song (Bank 0).
    Setup(Setup),
    /// A piece of text about the song (Bank 1).
    MetadataText(Packet<MetadataStatus>),
    /// A piece of text that goes along with the music (Bank 2).
    PerformanceText(Packet<PerformanceStatus>),
}

/// A setting of the song, in one packet (Status Bank 0, M2-104 Table 11).
///
/// Tempo, time signature and metronome apply to a whole group and carry no address.
///
/// # Examples
///
/// See the example on [`Data`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Setup {
    /// How fast the song is.
    SetTempo(SetTempo),
    /// How many beats are in a bar, and which note is one beat.
    SetTimeSignature(SetTimeSignature),
    /// When the metronome clicks.
    SetMetronome(SetMetronome),
    /// The key of the song.
    SetKeySignature(flex::Address, SetKeySignature),
    /// The chord being played.
    SetChordName(flex::Address, SetChordName),
}

/// One packet of a text message: up to 12 bytes of text, padded with zeros.
///
/// `S` says which text it is, a [`MetadataStatus`] or a [`PerformanceStatus`].
///
/// M2-104 section 7.5.9.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Packet<S> {
    /// Where it goes.
    pub address: flex::Address,
    /// Which text it is.
    pub status: S,
    /// The packet's place in the message.
    pub form: Form,
    /// The text bytes.
    pub bytes: [u8; 12],
}

/// The fields of a Set Time Signature message, such as 3/4 or 7/8.
///
/// These are the raw numbers of the packet. To get or make a musical [`TimeSignature`], convert
/// with `TryFrom`.
///
/// M2-104 section 7.5.4.
///
/// # Examples
///
/// ```
/// use tutti_music::TimeSignature;
/// use tutti_ump::flex::SetTimeSignature;
///
/// let waltz = TimeSignature::from_numbers(3, 4).unwrap();
/// let wire = SetTimeSignature::try_from(waltz).unwrap();
/// // A quarter note is written as 2, because 2 halvings of a whole note give it.
/// assert_eq!((wire.numerator, wire.denominator), (3, 2));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetTimeSignature {
    /// Beats per bar.
    pub numerator: u8,
    /// Which note is one beat, as the number of times a whole note is halved: 2 is a quarter note,
    /// 3 an eighth. `0` is non-standard.
    pub denominator: u8,
    /// How many 32nd notes the sender writes in 24 MIDI clocks, usually 8.
    pub number_of_32nd_notes: u8,
}

/// The message gives no usable time signature.
///
/// The numerator is 0 or over 64, or the denominator field is 0 (non-standard, M2-104 section
/// 7.5.4) or names a note shorter than a 64th. The limits are those of
/// [`BeatsPerBar`](tutti_music::BeatsPerBar) and [`NoteValue`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a numerator of {} over a denominator field of {} is no meter", .0.numerator, .0.denominator)]
pub struct NoMeterError(pub SetTimeSignature);

/// The time signature has no Set Time Signature message: its beat is a whole note.
///
/// That would be written 0, which the specification calls non-standard (M2-104 section 7.5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a whole-note denominator has no Set Time Signature message")]
pub struct WholeNoteDenominatorError(pub TimeSignature);

/// Returns the time signature a Set Time Signature message gives.
///
/// The numerator field is the beats per bar. The denominator field halves a whole note: 2 is
/// a quarter note, 3 an eighth. The third field, 32nd notes in 24 MIDI clocks, only says how
/// the sender writes a quarter note and is not read.
///
/// Returns [`NoMeterError`] for values a [`TimeSignature`] cannot hold; nothing is clamped.
///
/// # Examples
///
/// ```
/// use tutti_music::TimeSignature;
/// use tutti_ump::flex::SetTimeSignature;
///
/// let seven_eight = SetTimeSignature { numerator: 7, denominator: 3, number_of_32nd_notes: 8 };
/// assert_eq!(
///     TimeSignature::try_from(seven_eight),
///     Ok(TimeSignature::from_numbers(7, 8).unwrap())
/// );
/// ```
impl TryFrom<SetTimeSignature> for TimeSignature {
    type Error = NoMeterError;

    /// Refuses what the meter cannot hold, never clamps it: see [`NoMeterError`].
    fn try_from(wire: SetTimeSignature) -> Result<Self, NoMeterError> {
        // The field 0 would be a whole note, which section 7.5.4 calls non-standard.
        NoteValue::from_smf_exponent(wire.denominator)
            .filter(|&value| value != NoteValue::WHOLE)
            .and_then(|value| Self::from_numbers(u32::from(wire.numerator), value.get()))
            .ok_or(NoMeterError(wire))
    }
}

/// Returns the Set Time Signature fields for a time signature.
///
/// The 32nd-notes field is 8, the number in a quarter note (M2-104 section 7.5.4). Returns
/// [`WholeNoteDenominatorError`] if the beat is a whole note.
///
/// # Examples
///
/// ```
/// use tutti_music::TimeSignature;
/// use tutti_ump::flex::SetTimeSignature;
///
/// let seven_eight = TimeSignature::from_numbers(7, 8).unwrap();
/// let wire = SetTimeSignature::try_from(seven_eight).unwrap();
/// assert_eq!((wire.numerator, wire.denominator, wire.number_of_32nd_notes), (7, 3, 8));
/// assert_eq!(TimeSignature::try_from(wire), Ok(seven_eight));
/// ```
impl TryFrom<TimeSignature> for SetTimeSignature {
    type Error = WholeNoteDenominatorError;

    /// Refuses a whole-note denominator: see [`WholeNoteDenominatorError`].
    fn try_from(signature: TimeSignature) -> Result<Self, WholeNoteDenominatorError> {
        let denominator = signature.note_value().to_smf_exponent();
        if denominator == 0 {
            return Err(WholeNoteDenominatorError(signature));
        }
        Ok(Self {
            // A numerator is at most 64 and a note value a power of two at
            // most 64: both fit the wire's bytes, and the exponent is at most 6.
            numerator: signature.beats_per_bar().get() as u8,
            denominator,
            number_of_32nd_notes: 8,
        })
    }
}

/// When a metronome clicks and which clicks are accented (M2-104 section 7.5.5).
///
/// Times are counted in *MIDI clocks*, 24 to a quarter note. For the usual metronome of a time
/// signature, use `TryFrom`.
///
/// # Examples
///
/// ```
/// use tutti_music::TimeSignature;
/// use tutti_ump::flex::SetMetronome;
///
/// let common = SetMetronome::try_from(TimeSignature::from_numbers(4, 4).unwrap()).unwrap();
/// // One click per quarter note, the bar's first accented.
/// assert_eq!((common.clocks_per_click, common.accents.beats()), (24, 4));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetMetronome {
    /// MIDI clocks from one main click to the next.
    pub clocks_per_click: u8,
    /// How the bar is divided, each division starting with an accent.
    pub accents: BarAccents,
    /// Extra clicks within the beat, first group.
    pub subdivision_clicks_1: u8,
    /// Extra clicks within the beat, second group.
    pub subdivision_clicks_2: u8,
}

/// One beat of this time signature is not a whole number of MIDI clocks, as with a 64th note (a
/// clock and a half), so no metronome message can count it (M2-104 section 7.5.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a beat of 1/{} of a whole note is not a whole number of MIDI clocks", .0.note_value().get())]
pub struct NoWholeClocksError(pub TimeSignature);

/// Returns a metronome that clicks on each beat and accents the first of each bar.
///
/// One click is `4 * 24 / note value` MIDI clocks, the bar is not divided and there are no
/// extra clicks (M2-104 section 7.5.5). A whole-note beat works (96 clocks), though it has no
/// Set Time Signature ([`WholeNoteDenominatorError`]). Returns [`NoWholeClocksError`] if a
/// beat is not a whole number of clocks.
///
/// # Examples
///
/// ```
/// use tutti_music::TimeSignature;
/// use tutti_ump::flex::{SetMetronome, NoWholeClocksError};
///
/// let six_eight = SetMetronome::try_from(TimeSignature::from_numbers(6, 8).unwrap()).unwrap();
/// assert_eq!(six_eight.clocks_per_click, 12);
/// assert_eq!(six_eight.accents.parts(), [6, 0, 0]);
/// let sixty_fourth = TimeSignature::from_numbers(4, 64).unwrap();
/// assert_eq!(SetMetronome::try_from(sixty_fourth), Err(NoWholeClocksError(sixty_fourth)));
/// ```
impl TryFrom<TimeSignature> for SetMetronome {
    type Error = NoWholeClocksError;

    /// Refuses a note value whose beat is not a whole number of clocks: see
    /// [`NoWholeClocksError`].
    fn try_from(signature: TimeSignature) -> Result<Self, NoWholeClocksError> {
        let clocks = 4 * u32::from(system::Message::TIMING_CLOCKS_PER_QUARTER_NOTE);
        let value = signature.note_value().get();
        if !clocks.is_multiple_of(value) {
            return Err(NoWholeClocksError(signature));
        }
        // A bar has 1 to 64 beats, never zero.
        let beats = NonZeroU8::new(signature.beats_per_bar().get() as u8)
            .ok_or(NoWholeClocksError(signature))?;
        Ok(Self {
            // At most 96, for a whole note.
            clocks_per_click: (clocks / value) as u8,
            accents: BarAccents::Undivided(beats),
            subdivision_clicks_1: 0,
            subdivision_clicks_2: 0,
        })
    }
}

/// The key of the song: how many sharps or flats, and the home note.
///
/// M2-104 section 7.5.7.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::{KeySharpsFlats, Note, SetKeySignature};
/// use tutti_ump::reserved::MaybeReserved;
///
/// // D major: two sharps, tonic D.
/// let key = SetKeySignature {
///     sharps_flats: KeySharpsFlats::new(2),
///     tonic: Some(MaybeReserved::Value(Note::D)),
/// };
/// use tutti_ump::flex::{Address, Data, Setup};
/// use tutti_ump::{Group, Message, Ump};
///
/// let data = Data::Setup(Setup::SetKeySignature(Address::Group, key));
/// let message = Message::FlexData(Group::MIN, data);
/// assert_eq!(Ump::from(message).decode(), Ok(message));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetKeySignature {
    /// Sharps or flats; `None` (`-8` on the wire) is unknown or non-standard.
    pub sharps_flats: Option<KeySharpsFlats>,
    /// The home note; `None` is unknown or non-standard.
    pub tonic: Option<MaybeReserved<Note>>,
}

/// A sharp or flat on one note of a chord (M2-104 Tables 13 and 15).
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::SharpsFlats;
///
/// assert_eq!(SharpsFlats::try_from(0xF), Ok(SharpsFlats::Flat));
/// assert!(SharpsFlats::try_from(3).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum SharpsFlats {
    /// Two flats (`0xE`).
    DoubleFlat = 0xE,
    /// One flat (`0xF`).
    Flat = 0xF,
    /// Neither (`0x0`).
    Natural = 0x0,
    /// One sharp (`0x1`).
    Sharp = 0x1,
    /// Two sharps (`0x2`).
    DoubleSharp = 0x2,
}

impl TryFrom<u8> for SharpsFlats {
    type Error = Reserved;

    /// The accidental a field value names, or the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            0x0 => Ok(Self::Natural),
            0x1 => Ok(Self::Sharp),
            0x2 => Ok(Self::DoubleSharp),
            0xF => Ok(Self::Flat),
            0xE => Ok(Self::DoubleFlat),
            n => Err(Reserved::from_wire(n)),
        }
    }
}

impl From<SharpsFlats> for u8 {
    fn from(value: SharpsFlats) -> u8 {
        value as u8
    }
}

/// How a chord differs from its plain type: a note added, removed, raised or lowered.
///
/// M2-104 section 7.5.8. See [`Alteration`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum AlterationType {
    /// No change.
    None = 0,
    /// Add the degree.
    Add = 1,
    /// Leave the degree out.
    Subtract = 2,
    /// Raise the degree a half step, adding it if needed.
    Raise = 3,
    /// Lower the degree a half step, adding it if needed.
    Lower = 4,
}

impl TryFrom<u8> for AlterationType {
    type Error = Reserved;

    /// The kind a field value names (`0` to `4`), or the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            0 => Ok(Self::None),
            1 => Ok(Self::Add),
            2 => Ok(Self::Subtract),
            3 => Ok(Self::Raise),
            4 => Ok(Self::Lower),
            n => Err(Reserved::from_wire(n)),
        }
    }
}

impl From<AlterationType> for u8 {
    fn from(value: AlterationType) -> u8 {
        value as u8
    }
}

/// One change to a chord: what to do, and to which note of it.
///
/// M2-104 section 7.5.8.
///
/// # Examples
///
/// A "sharp ninth":
///
/// ```
/// use tutti_ump::flex::{Alteration, AlterationType};
/// use tutti_ump::midi1::data_types::U4;
/// use tutti_ump::reserved::MaybeReserved;
///
/// let sharp_nine = Alteration {
///     alteration_type: MaybeReserved::Value(AlterationType::Raise),
///     degree: U4::new(9).unwrap(),
/// };
/// assert_eq!(sharp_nine.degree.get(), 9);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Alteration {
    /// What to do.
    pub alteration_type: MaybeReserved<AlterationType>,
    /// Which note, counted up the scale: 1 is the root, 3 the third.
    pub degree: U4,
}

/// A note of a chord with its sharp or flat, such as B flat (M2-104 section 7.5.8, Tables 13 and
/// 15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChordPitch {
    /// The sharp or flat.
    pub sharps_flats: MaybeReserved<SharpsFlats>,
    /// The letter.
    pub note: MaybeReserved<Note>,
}

/// The lowest note of a chord, when it is not the root, and a chord built on it.
///
/// M2-104 section 7.5.8.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChordBass {
    /// The bass note; `None` is the chord's own tonic (sharps/flats `-8`, note `0`).
    pub pitch: Option<ChordPitch>,
    /// The chord on the bass note; `0` means none.
    pub chord_type: MaybeReserved<ChordType>,
    /// Up to two changes to that chord.
    pub alterations: [Alteration; 2],
}

/// The chord being played, such as C major 7 over E (M2-104 section 7.5.8).
///
/// # Examples
///
/// A plain C chord, with no alterations and the root in the bass:
///
/// ```
/// use tutti_ump::flex::*;
/// use tutti_ump::midi1::data_types::U4;
/// use tutti_ump::reserved::MaybeReserved::Value;
///
/// let none = Alteration { alteration_type: Value(AlterationType::None), degree: U4::MIN };
/// let c = SetChordName {
///     tonic_sharps_flats: Value(SharpsFlats::Natural),
///     chord_tonic_note: Some(Value(Note::C)),
///     chord_type: Value(ChordType::new(1).unwrap()), // major
///     alterations: [none; 4],
///     bass: ChordBass {
///         pitch: None,
///         chord_type: Value(ChordType::new(0).unwrap()),
///         alterations: [none; 2],
///     },
/// };
/// // It survives the trip through a packet.
/// use tutti_ump::{Group, Message, Ump};
///
/// let chord = Data::Setup(Setup::SetChordName(Address::Group, c));
/// let message = Message::FlexData(Group::MIN, chord);
/// assert_eq!(Ump::from(message).decode(), Ok(message));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetChordName {
    /// The sharp or flat of the root.
    pub tonic_sharps_flats: MaybeReserved<SharpsFlats>,
    /// The root (Chord Tonic Note); `None` is unknown, or no chord.
    pub chord_tonic_note: Option<MaybeReserved<Note>>,
    /// The kind of chord.
    pub chord_type: MaybeReserved<ChordType>,
    /// Up to four changes to it.
    pub alterations: [Alteration; 4],
    /// The bass note.
    pub bass: ChordBass,
}

/// Which kind of [`MetadataText`](crate::flex::MetadataText) a packet belongs to (Status Bank 1,
/// M2-104 Table 16).
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::MetadataStatus;
///
/// assert_eq!(MetadataStatus::ComposerName.code(), 0x05);
/// assert_eq!(MetadataStatus::from_code(0x05), Some(MetadataStatus::ComposerName));
/// assert_eq!(MetadataStatus::from_code(0x0D), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum MetadataStatus {
    /// Text whose meaning is not defined.
    UnknownMetadataTextEvent = 0x00,
    /// The name of the project.
    ProjectName = 0x01,
    /// The name of the composition.
    CompositionName = 0x02,
    /// The name of the clip.
    MidiClipName = 0x03,
    /// The copyright notice.
    CopyrightNotice = 0x04,
    /// The composer.
    ComposerName = 0x05,
    /// The lyricist.
    LyricistName = 0x06,
    /// The arranger.
    ArrangerName = 0x07,
    /// The publisher.
    PublisherName = 0x08,
    /// The primary performer.
    PrimaryPerformerName = 0x09,
    /// The accompanying performer.
    AccompanyingPerformerName = 0x0a,
    /// The recording date, as ISO 8601 text.
    RecordingConcertDate = 0x0b,
    /// The recording location.
    RecordingConcertLocation = 0x0c,
}

impl MetadataStatus {
    /// Every kind, in Table 16 order, which is also the order of their codes.
    pub const ALL: [Self; 13] = [
        Self::UnknownMetadataTextEvent,
        Self::ProjectName,
        Self::CompositionName,
        Self::MidiClipName,
        Self::CopyrightNotice,
        Self::ComposerName,
        Self::LyricistName,
        Self::ArrangerName,
        Self::PublisherName,
        Self::PrimaryPerformerName,
        Self::AccompanyingPerformerName,
        Self::RecordingConcertDate,
        Self::RecordingConcertLocation,
    ];

    /// Returns the Status number in the packet.
    ///
    /// # Examples
    ///
    /// See the example on [`MetadataStatus`].
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Returns the kind with Status number `code`, or `None` if Table 16 lists none.
    ///
    /// # Examples
    ///
    /// See the example on [`MetadataStatus`].
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        if (code as usize) < Self::ALL.len() {
            Some(Self::ALL[code as usize])
        } else {
            None
        }
    }
}

/// Which kind of [`PerformanceText`](crate::flex::PerformanceText) a packet belongs to (Status
/// Bank 2, M2-104 Table 16).
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::PerformanceStatus;
///
/// assert_eq!(PerformanceStatus::Lyrics.code(), 0x01);
/// assert_eq!(PerformanceStatus::from_code(0x05), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum PerformanceStatus {
    /// Text whose meaning is not defined.
    UnknownPerformanceTextEvents = 0x00,
    /// The lyrics.
    Lyrics = 0x01,
    /// The language of the lyrics.
    LyricsLanguage = 0x02,
    /// Ruby text: a pronunciation guide for the lyrics.
    Ruby = 0x03,
    /// The language of the ruby text.
    RubyLanguage = 0x04,
}

impl PerformanceStatus {
    /// Every kind, in Table 16 order, which is also the order of their codes.
    pub const ALL: [Self; 5] = [
        Self::UnknownPerformanceTextEvents,
        Self::Lyrics,
        Self::LyricsLanguage,
        Self::Ruby,
        Self::RubyLanguage,
    ];

    /// Returns the Status number in the packet.
    ///
    /// # Examples
    ///
    /// See the example on [`PerformanceStatus`].
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Returns the kind with Status number `code`, or `None` if Table 16 lists none.
    ///
    /// # Examples
    ///
    /// See the example on [`PerformanceStatus`].
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        if (code as usize) < Self::ALL.len() {
            Some(Self::ALL[code as usize])
        } else {
            None
        }
    }
}

/// Which text a packet belongs to: its Status Bank and Status (M2-104 Table 16).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// Text about the song (Status Bank 1).
    Metadata(MetadataStatus),
    /// Text that goes along with the music (Status Bank 2).
    Performance(PerformanceStatus),
}

impl From<Packet<Status>> for Data {
    fn from(packet: Packet<Status>) -> Self {
        let Packet {
            address,
            status,
            form,
            bytes,
        } = packet;
        match status {
            Status::Metadata(status) => Self::MetadataText(Packet {
                address,
                status,
                form,
                bytes,
            }),
            Status::Performance(status) => Self::PerformanceText(Packet {
                address,
                status,
                form,
                bytes,
            }),
        }
    }
}

impl Data {
    /// Returns the packet of a text message, or `None` for a [`Setup`] message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::flex::{Data, SetTempo, Setup};
    ///
    /// assert_eq!(Data::Setup(Setup::SetTempo(SetTempo::new(50_000_000))).text(), None);
    /// ```
    #[must_use]
    pub fn text(self) -> Option<Packet<Status>> {
        let (address, status, form, bytes) = match self {
            Self::Setup(_) => return None,
            Self::MetadataText(p) => (p.address, Status::Metadata(p.status), p.form, p.bytes),
            Self::PerformanceText(p) => (p.address, Status::Performance(p.status), p.form, p.bytes),
        };
        Some(Packet {
            address,
            status,
            form,
            bytes,
        })
    }
}

/// The kind of a chord, such as major or minor seventh: a number from 0 to 27 (M2-104 Table 14).
///
/// A number the table reserves is read as [`MaybeReserved::Reserved`], not as this type.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::ChordType;
///
/// assert_eq!(ChordType::new(27).unwrap().get(), 27);
/// assert!(ChordType::new(28).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 0, max = 27))]
pub struct ChordType(u8);

/// The sharps (positive) or flats (negative) of a key, `-7` to `7` (M2-104 section 7.5.7).
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::KeySharpsFlats;
///
/// assert_eq!(KeySharpsFlats::new(-3).unwrap().get(), -3); // three flats
/// assert!(KeySharpsFlats::new(8).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = -7, max = 7))]
pub struct KeySharpsFlats(i8);
