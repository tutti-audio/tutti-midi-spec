//! The Flex Data values (M2-104 section 7.5): the wire's integers and enums of
//! Set Tempo, Time Signature, SetMetronome, Key Signature, Chord Name and the text
//! Statuses. [`Message`](crate::Message) holds a [`Data`]; the writer and the
//! reader of the text sit above both.

use crate::flex;
use core::num::NonZeroU8;

use tutti_units::Unit;

use tutti_music::TimeSignature;

use crate::Form;
use crate::flex::{BarAccents, SetTempo};
use crate::reserved::MaybeReserved;
use crate::reserved::Reserved;
use tutti_midi1::MidiChannel;
use tutti_midi1::data_types::U4;
use tutti_midi1::system;

/// Where a Flex Data message goes (Table 10): one Channel, or the whole Group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Address {
    /// The Channel in the packet's Group.
    Channel(MidiChannel),
    /// The Group.
    Group,
    /// A reserved address (2 or 3), as read.
    Reserved(Reserved),
}

/// A note note: `A` is 1 to `G` is 7. The field's `0` is `None` where a
/// message uses it, and `8` to `15` are reserved: a
/// [`MaybeReserved::Reserved`].
///
/// M2-104 section 7.5.7 (Tonic Note Field) and section 7.5.8 (Chord Tonic Note, Bass Note).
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
            n => Err(Reserved::wire(n)),
        }
    }
}

impl From<Note> for u8 {
    fn from(value: Note) -> u8 {
        value as u8
    }
}

/// The Flex Data messages by Status Bank (M2-104 Table 11), one packet each. A text
/// message is several packets, joined by a [`TextAssembler`](crate::flex::TextAssembler)
/// and written from a [`MetadataText`](crate::flex::MetadataText) or a
/// [`PerformanceText`](crate::flex::PerformanceText).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Data {
    /// Bank 0, Setup and Performance Events.
    Setup(Setup),
    /// Bank 1, Metadata Text: one packet of a text message.
    MetadataText(Packet<MetadataStatus>),
    /// Bank 2, Performance Text: one packet of a text message.
    PerformanceText(Packet<PerformanceStatus>),
}

/// The Setup and Performance Events of Status Bank 0 (Table 11). Set Tempo, Set Time
/// Signature and Set Metronome are Group messages and carry no address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Setup {
    /// Set Tempo.
    SetTempo(SetTempo),
    /// Set Time Signature.
    SetTimeSignature(SetTimeSignature),
    /// Set Metronome.
    SetMetronome(SetMetronome),
    /// Set Key Signature.
    SetKeySignature(flex::Address, SetKeySignature),
    /// Set Chord Name.
    SetChordName(flex::Address, SetChordName),
}

/// One packet of a text message of the Status Bank whose Status is `S`: its 12 bytes,
/// zero-padded (M2-104 section 7.5.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Packet<S> {
    /// Where it goes.
    pub address: flex::Address,
    /// Which text of the bank.
    pub status: S,
    /// The packet's place in the message.
    pub form: Form,
    /// The bytes.
    pub bytes: [u8; 12],
}

/// The time signature of a Flex Data message: `numerator` beats per bar,
/// `denominator` as a negative power of 2 (2 is a quarter note, 3 an eighth),
/// and `number_of_32nd_notes`, the number of 32nd notes in 24 MIDI clocks
/// (M2-104 section 7.5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetTimeSignature {
    /// The numerator field.
    pub numerator: u8,
    /// The denominator as a negative power of 2; `0` is non-standard.
    pub denominator: u8,
    /// 1/32 notes in 24 MIDI clocks.
    pub number_of_32nd_notes: u8,
}

/// A Set Time Signature message that declares no meter: the numerator is 0 or
/// above 64 ([`BeatsPerBar`](tutti_music::BeatsPerBar)'s ceiling), the
/// denominator field is 0 (non-standard, M2-104 section 7.5.4), or it names a
/// note shorter than a 64th note ([`NoteValue`](tutti_music::NoteValue)'s
/// ceiling).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a numerator of {} over a denominator field of {} is no meter", .0.numerator, .0.denominator)]
pub struct NoMeterError(pub SetTimeSignature);

/// A meter with no Set Time Signature message: a whole-note denominator would
/// need the exponent 0, which is non-standard (M2-104 section 7.5.4) and which
/// [`TryFrom<SetTimeSignature>`](TimeSignature) reads as no meter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a whole-note denominator has no Set Time Signature message")]
pub struct WholeNoteDenominatorError(pub TimeSignature);

/// The meter a Set Time Signature message declares: the numerator field is the
/// beats per bar, the denominator field a negative power of 2 (2 is a quarter
/// note, 3 an eighth).
///
/// What the meter holds is what [`TimeSignature`] holds, not what the field's
/// bytes could: a numerator over 64 or a note shorter than a 64th note is
/// [`NoMeterError`], and those limits are `tutti-music`'s
/// ([`BeatsPerBar`](tutti_music::BeatsPerBar), [`NoteValue`](tutti_music::NoteValue)).
///
/// The message's third field, the number of 1/32 notes in 24 MIDI Clocks, is
/// how the sender relates a quarter note to its notation and does not change
/// the meter; it is not read.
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
        // The field is an exponent, so a shift past the word is no note value.
        let value = 1u32
            .checked_shl(u32::from(wire.denominator))
            .filter(|_| wire.denominator != 0);
        value
            .and_then(|value| Self::from_numbers(u32::from(wire.numerator), value))
            .ok_or(NoMeterError(wire))
    }
}

/// The Set Time Signature fields that declare a meter: the inverse of
/// `TimeSignature::try_from`. The numerator is the beats per bar, the
/// denominator the exponent of the note value (a quarter note is 2, an eighth
/// 3), and the 1/32 notes in 24 MIDI clocks is 8, the 32nds in a quarter note,
/// which the 24-per-quarter clock fixes (section 7.5.4).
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
        let denominator = signature.note_value().get().trailing_zeros() as u8;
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

/// The metronome settings of a Flex Data message: clocks per click, bar accents
/// and subdivision clicks (M2-104 section 7.5.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetMetronome {
    /// MIDI clocks per primary click.
    pub clocks_per_click: u8,
    /// How the bar divides, its parts adding up to the bar's beats.
    pub accents: BarAccents,
    /// The number of clicks in the first subdivision group.
    pub subdivision_clicks_1: u8,
    /// The number of clicks in the second subdivision group.
    pub subdivision_clicks_2: u8,
}

/// A meter whose beat is not a whole number of MIDI clocks: a Set Metronome counts its
/// primary click in clocks (section 7.5.5), and a 64th note is a clock and a half.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a beat of 1/{} of a whole note is not a whole number of MIDI clocks", .0.note_value().get())]
pub struct NoWholeClocksError(pub TimeSignature);

/// The Set Metronome of a metronome that clicks once on each beat of a meter and accents the
/// bar's first beat (section 7.5.5): the primary click is a beat, which is `4 * 24 / note value`
/// MIDI clocks (24 Timing Clocks make a quarter note), the bar is undivided (Part 1 the beats
/// per bar, Parts 2 and 3 zero) and no subdivision clicks sound. A whole note has one (96
/// clocks), though its Set Time Signature does not ([`WholeNoteDenominatorError`]).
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
        let clocks = 4 * system::Message::TIMING_CLOCKS_PER_QUARTER_NOTE;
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

/// The key of a Flex Data message: a number of sharps or flats and the tonic
/// (M2-104 section 7.5.7).
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::{SetKeySignature, Note, KeySharpsFlats};
/// use tutti_ump::reserved::MaybeReserved;
///
/// // D major: two sharps, tonic D.
/// let key = SetKeySignature {
///     sharps_flats: KeySharpsFlats::new(2),
///     tonic: Some(MaybeReserved::Value(Note::D)),
/// };
/// assert_eq!(key.tonic, Some(MaybeReserved::Value(Note::D)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetKeySignature {
    /// Sharps or flats; `None` for the field's `-8`, unknown or non-standard.
    pub sharps_flats: Option<KeySharpsFlats>,
    /// The tonic; `None` is unknown or non-standard.
    pub tonic: Option<MaybeReserved<Note>>,
}

/// An accidental on a chord note (Tables 13 and 15). A value the tables
/// reserve is a [`MaybeReserved::Reserved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum SharpsFlats {
    /// Two flats (`0xE`).
    DoubleFlat = 0xE,
    /// One flat (`0xF`).
    Flat = 0xF,
    /// Natural (`0x0`).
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
            n => Err(Reserved::wire(n)),
        }
    }
}

impl From<SharpsFlats> for u8 {
    fn from(value: SharpsFlats) -> u8 {
        value as u8
    }
}

/// What an alteration does to a chord degree. A reserved type (`5` to `15`) is
/// a [`MaybeReserved::Reserved`].
///
/// M2-104 section 7.5.8 (Alteration Type and Alteration Degree Fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum AlterationType {
    /// No alteration.
    None = 0,
    /// Add the degree.
    Add = 1,
    /// Subtract the degree.
    Subtract = 2,
    /// Raise the degree, adding it if needed.
    Raise = 3,
    /// Lower the degree, adding it if needed.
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
            n => Err(Reserved::wire(n)),
        }
    }
}

impl From<AlterationType> for u8 {
    fn from(value: AlterationType) -> u8 {
        value as u8
    }
}

/// A chord alteration: a kind and the degree it acts on.
///
/// M2-104 section 7.5.8 (Alteration Type and Alteration Degree Fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Alteration {
    /// What it does.
    pub alteration_type: MaybeReserved<AlterationType>,
    /// The degree (1 is the root, 3 the third).
    pub degree: U4,
}

/// A chord note with its accidental.
///
/// M2-104 section 7.5.8 (Tonic or Bass Sharps/Flats, with Chord Tonic Note or Bass Note; Tables 13 and 15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChordPitch {
    /// The accidental.
    pub sharps_flats: MaybeReserved<SharpsFlats>,
    /// The note letter.
    pub note: MaybeReserved<Note>,
}

/// A chord's bass note and the chord on it.
///
/// M2-104 section 7.5.8 (Bass Sharps/Flats, Bass Note and Bass Chord Type Fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChordBass {
    /// The bass note; `None` is the chord's own tonic (sharps/flats `-8`,
    /// note `0`).
    pub pitch: Option<ChordPitch>,
    /// The bass chord type; `0` clears the bass chord.
    pub chord_type: MaybeReserved<ChordType>,
    /// Up to two alterations of the bass chord.
    pub alterations: [Alteration; 2],
}

/// A chord of a Flex Data message: its tonic, type, alterations and bass
/// (M2-104 section 7.5.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SetChordName {
    /// The tonic's accidental.
    pub tonic_sharps_flats: MaybeReserved<SharpsFlats>,
    /// The Chord Tonic Note; `None` is unknown (no chord).
    pub chord_tonic_note: Option<MaybeReserved<Note>>,
    /// The chord type.
    pub chord_type: MaybeReserved<ChordType>,
    /// Up to four alterations.
    pub alterations: [Alteration; 4],
    /// The bass.
    pub bass: ChordBass,
}

/// The Status of a Metadata Text message (Status Bank 1, Table 16).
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
    /// Every Status of the bank, in Table 16 order: the Status field of its message is
    /// the position.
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

    /// The Status field of the message.
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// The Status whose field is `code`; `None` for a value Table 16 does not list.
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        if (code as usize) < Self::ALL.len() {
            Some(Self::ALL[code as usize])
        } else {
            None
        }
    }
}

/// The Status of a Performance Text message (Status Bank 2, Table 16).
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
    /// Every Status of the bank, in Table 16 order: the Status field of its message is
    /// the position.
    pub const ALL: [Self; 5] = [
        Self::UnknownPerformanceTextEvents,
        Self::Lyrics,
        Self::LyricsLanguage,
        Self::Ruby,
        Self::RubyLanguage,
    ];

    /// The Status field of the message.
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// The Status whose field is `code`; `None` for a value Table 16 does not list.
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        if (code as usize) < Self::ALL.len() {
            Some(Self::ALL[code as usize])
        } else {
            None
        }
    }
}

/// The Status Bank and Status of a text message (Table 16).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// Status Bank 1.
    Metadata(MetadataStatus),
    /// Status Bank 2.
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
    /// The packet of a text message of either bank, with the bank in its [`Status`]; `None`
    /// for a Setup message.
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

/// A chord type, `0x00..=0x1B` (Table 14). A reserved type read from the
/// wire is a [`MaybeReserved::Reserved`], not a value of
/// this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 0, max = 27))]
pub struct ChordType(u8);

/// Sharps (positive) or flats (negative) in a key signature, `-7..=7`.
///
/// M2-104 section 7.5.7 (Sharps/Flats Field).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = -7, max = 7))]
pub struct KeySharpsFlats(i8);
