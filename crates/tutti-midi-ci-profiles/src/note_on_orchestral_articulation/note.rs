//! The articulation inside a Note On and a Note Off.
//!
//! While the Profile is on, the attribute type `0x10` to `0x1F` of a Note On is the
//! *Classification* (the family of articulation), and the 16 bits of attribute data hold the
//! *Subclass*, Variation, bow or hand direction, a restart flag and the string (M2-123 section 4.1,
//! Figure 1). [`NoteOn`] types all of them, so a value the specification keeps unused cannot be
//! written. Reading one from a message refuses it with an [`Error`]. [`NoteOff`] is the Note Off's
//! side (section 7, Figure 2).
//!
//! The Profile's controllers (section 8), the mutes and the playing position, are next to these.

use tutti_midi_derive::WireEnum;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::data_types::U4;
use tutti_ump::midi2;
use tutti_ump::midi2::Velocity;
use tutti_ump::midi2::{Attribute, OtherAttribute};
use tutti_ump::reserved::MaybeReserved;

use super::subclass;

/// The attribute of an articulation type `kind` (`0x10..=0x1F`) with `data`.
const fn other_attribute(kind: u8, data: u16) -> Attribute {
    match OtherAttribute::new(kind, data) {
        Ok(other) => Attribute::Other(other),
        Err(_) => panic!("an articulation type is 0x10..=0x1F"),
    }
}

/// One of the six Classifications `0x1A` to `0x1F` for custom, library or device specific sounds
/// (M2-123 §4.1, Attribute Classifications 11 to 16), whose Subclass the manufacturer indexes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum CustomClassification {
    /// Custom Classification 11 (attribute type `0x1A`).
    #[wire(0x1A)]
    Number11,
    /// Custom Classification 12 (attribute type `0x1B`).
    #[wire(0x1B)]
    Number12,
    /// Custom Classification 13 (attribute type `0x1C`).
    #[wire(0x1C)]
    Number13,
    /// Custom Classification 14 (attribute type `0x1D`).
    #[wire(0x1D)]
    Number14,
    /// Custom Classification 15 (attribute type `0x1E`).
    #[wire(0x1E)]
    Number15,
    /// Custom Classification 16 (attribute type `0x1F`).
    #[wire(0x1F)]
    Number16,
}

/// A family of articulations, set by the attribute type (M2-123 section 5.1, Table 7).
///
/// Attribute types `0x18` and `0x19` are reserved and are not one.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::note_on_orchestral_articulation::Classification;
///
/// assert_eq!(Classification::try_from(0x11), Ok(Classification::Shorts));
/// assert!(Classification::try_from(0x18).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Classification {
    /// `0x10`: Core Sounds - Sustains and Strikes.
    Core,
    /// `0x11`: Staccatos and Shorts.
    Shorts,
    /// `0x12`: Same Note Trills/Repeats.
    SameNote,
    /// `0x13`: Intervallic Trills.
    IntervallicTrills,
    /// `0x14`: Additional Colors - Sustained.
    AdditionalColors,
    /// `0x15`: Pitch and Dynamic Gestures.
    Gestures,
    /// `0x16`: Scales, Runs and Arpeggios.
    Runs,
    /// `0x17`: Effects and Noises.
    Effects,
    /// `0x1A` to `0x1F`: custom sounds.
    Custom(CustomClassification),
}

impl Classification {
    /// The eight defined Classifications, in the order of the attribute type.
    pub const STANDARD: &'static [Self] = &[
        Self::Core,
        Self::Shorts,
        Self::SameNote,
        Self::IntervallicTrills,
        Self::AdditionalColors,
        Self::Gestures,
        Self::Runs,
        Self::Effects,
    ];

    /// The number to show a user, 1 to 16: the attribute type less `0x0F` (M2-123 §4.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::Classification;
    ///
    /// assert_eq!(Classification::Core.number(), 1);
    /// ```
    #[must_use]
    pub const fn number(self) -> u8 {
        self.attribute_type() - 0x0F
    }

    /// The attribute type, `0x10` to `0x17` or `0x1A` to `0x1F`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::Classification;
    ///
    /// assert_eq!(Classification::Core.attribute_type(), 0x10);
    /// ```
    #[must_use]
    pub const fn attribute_type(self) -> u8 {
        match self {
            Self::Core => 0x10,
            Self::Shorts => 0x11,
            Self::SameNote => 0x12,
            Self::IntervallicTrills => 0x13,
            Self::AdditionalColors => 0x14,
            Self::Gestures => 0x15,
            Self::Runs => 0x16,
            Self::Effects => 0x17,
            Self::Custom(custom) => custom.get(),
        }
    }
}

impl TryFrom<u8> for Classification {
    type Error = Error;

    /// Returns the Classification that an attribute type names.
    ///
    /// # Errors
    ///
    /// [`Error::ReservedClassification`] for `0x18` and `0x19`;
    /// [`Error::NotAnArticulation`] for a type outside `0x10` to
    /// `0x1F`.
    fn try_from(kind: u8) -> Result<Self, Error> {
        match kind {
            0x10 => Ok(Self::Core),
            0x11 => Ok(Self::Shorts),
            0x12 => Ok(Self::SameNote),
            0x13 => Ok(Self::IntervallicTrills),
            0x14 => Ok(Self::AdditionalColors),
            0x15 => Ok(Self::Gestures),
            0x16 => Ok(Self::Runs),
            0x17 => Ok(Self::Effects),
            0x18 | 0x19 => Err(Error::ReservedClassification(kind)),
            0x1A..=0x1F => match CustomClassification::new(kind) {
                Some(custom) => Ok(Self::Custom(custom)),
                None => Err(Error::NotAnArticulation(kind)),
            },
            _ => Err(Error::NotAnArticulation(kind)),
        }
    }
}

/// One way of playing a note: a family and an articulation within it.
///
/// The family is the [`Classification`] and the articulation within it the *Subclass* (M2-123
/// section 5.2). Each family has its own table, so a Subclass of one cannot be written under
/// another.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Articulation, subclass};
///
/// let pizzicato = Articulation::Shorts(subclass::Shorts::Pizzicato);
/// assert_ne!(pizzicato, Articulation::NORMAL);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Articulation {
    /// Classification `0x10`.
    Core(subclass::Core),
    /// Classification `0x11`.
    Shorts(subclass::Shorts),
    /// Classification `0x12`.
    SameNote(subclass::SameNote),
    /// Classification `0x13`.
    IntervallicTrills(subclass::IntervallicTrills),
    /// Classification `0x14`.
    AdditionalColors(subclass::AdditionalColors),
    /// Classification `0x15`.
    Gestures(subclass::Gestures),
    /// Classification `0x16`.
    Runs(subclass::Runs),
    /// Classification `0x17`.
    Effects(subclass::Effects),
    /// Classifications `0x1A` to `0x1F`: the manufacturer indexes the Subclass.
    Custom(CustomClassification, U4),
}

impl Articulation {
    /// The articulation of a Normal Sustains and Strikes note, Subclass `0x0` of
    /// Classification `0x10`: the sound M2-123 §6.1 falls back to.
    pub const NORMAL: Self = Self::Core(subclass::Core::NormalPart1);

    /// Returns the Classification.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Articulation, Classification};
    ///
    /// assert_eq!(Articulation::NORMAL.classification(), Classification::Core);
    /// ```
    #[must_use]
    pub const fn classification(self) -> Classification {
        match self {
            Self::Core(_) => Classification::Core,
            Self::Shorts(_) => Classification::Shorts,
            Self::SameNote(_) => Classification::SameNote,
            Self::IntervallicTrills(_) => Classification::IntervallicTrills,
            Self::AdditionalColors(_) => Classification::AdditionalColors,
            Self::Gestures(_) => Classification::Gestures,
            Self::Runs(_) => Classification::Runs,
            Self::Effects(_) => Classification::Effects,
            Self::Custom(custom, _) => Classification::Custom(custom),
        }
    }

    /// Returns how this articulation says the note ends, or `None` if the Note Off decides
    /// (M2-123 §7.2). A Staccato or Short ends by itself, Legato and Molto Legato join the note
    /// to the next, and Pitch Fall End and Pitch Rise End end the note in a fall or a rise. A
    /// receiver may use it to end the note, and a receiver that takes its ending from the Note
    /// Off need not.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Articulation, DeclaredEnding, subclass};
    ///
    /// let pizzicato = Articulation::Shorts(subclass::Shorts::Pizzicato);
    /// assert_eq!(pizzicato.declared_ending(), Some(DeclaredEnding::StopsBeforeNoteOff));
    /// assert_eq!(Articulation::NORMAL.declared_ending(), None);
    /// ```
    #[must_use]
    pub const fn declared_ending(self) -> Option<DeclaredEnding> {
        match self {
            Self::Shorts(_) => Some(DeclaredEnding::StopsBeforeNoteOff),
            Self::Core(subclass::Core::Legato | subclass::Core::MoltoLegato) => {
                Some(DeclaredEnding::TransitionsToFollowingNote)
            }
            Self::Gestures(subclass::Gestures::PitchFallEnd) => Some(DeclaredEnding::PitchFall),
            Self::Gestures(subclass::Gestures::PitchRiseEnd) => Some(DeclaredEnding::PitchRise),
            _ => None,
        }
    }

    /// Returns the 4-bit Subclass value.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::Articulation;
    ///
    /// assert_eq!(Articulation::NORMAL.subclass().get(), 0);
    /// ```
    #[must_use]
    pub const fn subclass(self) -> U4 {
        match self {
            Self::Core(s) => U4::masked(s.get()),
            Self::Shorts(s) => U4::masked(s.get()),
            Self::SameNote(s) => U4::masked(s.get()),
            Self::IntervallicTrills(s) => U4::masked(s.get()),
            Self::AdditionalColors(s) => U4::masked(s.get()),
            Self::Gestures(s) => U4::masked(s.get()),
            Self::Runs(s) => U4::masked(s.get()),
            Self::Effects(s) => U4::masked(s.get()),
            Self::Custom(_, subclass) => subclass,
        }
    }

    /// Returns the articulation of a Classification and Subclass.
    ///
    /// # Errors
    ///
    /// [`Error::ReservedSubclass`] when the Classification's table
    /// reserves the Subclass.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Articulation, Classification};
    /// use tutti_midi1::data_types::U4;
    ///
    /// let first = Articulation::from_parts(Classification::Core, U4::masked(0));
    /// assert_eq!(first, Ok(Articulation::NORMAL));
    /// ```
    pub fn from_parts(classification: Classification, subclass: U4) -> Result<Self, Error> {
        let reserved = Error::ReservedSubclass {
            classification,
            subclass,
        };
        let raw = subclass.get();
        match classification {
            Classification::Core => subclass::Core::new(raw).map(Self::Core),
            Classification::Shorts => subclass::Shorts::new(raw).map(Self::Shorts),
            Classification::SameNote => subclass::SameNote::new(raw).map(Self::SameNote),
            Classification::IntervallicTrills => {
                subclass::IntervallicTrills::new(raw).map(Self::IntervallicTrills)
            }
            Classification::AdditionalColors => {
                subclass::AdditionalColors::new(raw).map(Self::AdditionalColors)
            }
            Classification::Gestures => subclass::Gestures::new(raw).map(Self::Gestures),
            Classification::Runs => subclass::Runs::new(raw).map(Self::Runs),
            Classification::Effects => subclass::Effects::new(raw).map(Self::Effects),
            Classification::Custom(custom) => Some(Self::Custom(custom, subclass)),
        }
        .ok_or(reserved)
    }
}

/// The direction of a bow or pluck, or which hand strikes.
///
/// M2-123 section 4.1, Table 5 calls it the stroke direction. The value `0x3` is reserved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, WireEnum)]
pub enum Direction {
    /// `0x0`: determined by the receiver.
    #[default]
    #[wire(0x0)]
    Automatic,
    /// `0x1`: the stroke downwards; in pizzicato or striking, the right hand.
    #[wire(0x1)]
    Down,
    /// `0x2`: the stroke upwards; in pizzicato or striking, the left hand.
    #[wire(0x2)]
    Up,
}

/// Which string of an instrument a note is played on (M2-123 section 4.1, Table 6).
///
/// For an instrument without strings, the values may mean other fingerings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, WireEnum)]
pub enum StringAssignment {
    /// `0x0`: none; the receiver may determine it.
    #[default]
    #[wire(0x0)]
    NoStringAssignment,
    /// `0x1`: the first string, highest pitched.
    #[wire(0x1)]
    First,
    /// `0x2`: the second string.
    #[wire(0x2)]
    Second,
    /// `0x3`: the third string.
    #[wire(0x3)]
    Third,
    /// `0x4`: the fourth string.
    #[wire(0x4)]
    Fourth,
    /// `0x5`: the fifth string.
    #[wire(0x5)]
    Fifth,
    /// `0x6`: the sixth string.
    #[wire(0x6)]
    Sixth,
    /// `0x7`: another string.
    #[wire(0x7)]
    Other,
}

/// Why a message does not carry an articulation.
///
/// The rules are those of M2-123 sections 4.1, 5.1 and 7.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The attribute type is not `0x10` to `0x1F` (Note On) or `0x10` (Note
    /// Off): a receiver chooses the articulation itself (M2-123 §5.1).
    #[error("attribute type {0:#04x} is not an articulation")]
    NotAnArticulation(u8),
    /// The message is not a Note On.
    #[error("the message is not a Note On")]
    NotANoteOn,
    /// The message is not a Note Off.
    #[error("the message is not a Note Off")]
    NotANoteOff,
    /// Attribute types `0x18` and `0x19` are reserved (M2-123 §5.2.9).
    #[error("attribute type {0:#04x} is a reserved Classification")]
    ReservedClassification(u8),
    /// The Classification's table reserves the Subclass (M2-123 §5.2).
    #[error("Subclass {} of {classification:?} is reserved", .subclass.get())]
    ReservedSubclass {
        /// The Classification.
        classification: Classification,
        /// The Subclass.
        subclass: U4,
    },
    /// The Note Off Subclass is one Table 17 reserves.
    #[error("Note Off Subclass {} is reserved", .0.get())]
    ReservedEnding(U4),
    /// A reserved bit of the attribute data is set (M2-123 Figures 1 and 2).
    #[error("reserved attribute data bits {0:#06x} are set")]
    ReservedBits(u16),
}

/// The 16 bits of an articulation's attribute data: the one place the position of each field is.
/// A Note On's (M2-123 Figure 1) are Subclass 15-12, Variation 11-8, direction 7-6, reserved 5-4,
/// reset round robin 3 and string 2-0; a Note Off's (Figure 2) Subclass 15-12, Variation 11-8,
/// reserved 7-3 and string 2-0.
#[derive(Clone, Copy)]
struct AttributeData(u16);

/// The raw stroke bits of a stroke field.
const fn stroke_raw(stroke: MaybeReserved<Direction>) -> u8 {
    match stroke {
        MaybeReserved::Value(stroke) => stroke.get(),
        MaybeReserved::Reserved(raw) => raw.get(),
    }
}

impl AttributeData {
    /// The bits a Note On reserves.
    const ON_RESERVED: u16 = 0x0030;
    /// The bits a Note Off reserves.
    const OFF_RESERVED: u16 = 0x00F8;

    /// The Subclass and Variation fields.
    const fn head(subclass: U4, variation: U4) -> u16 {
        (subclass.get() as u16) << 12 | (variation.get() as u16) << 8
    }

    const fn subclass(self) -> U4 {
        U4::masked((self.0 >> 12) as u8)
    }

    const fn variation(self) -> U4 {
        U4::masked((self.0 >> 8) as u8)
    }

    /// The stroke direction: `0x3`, which Table 5 reserves, is kept as the raw read.
    fn stroke(self) -> MaybeReserved<Direction> {
        MaybeReserved::from_raw((self.0 >> 6 & 0x3) as u8)
    }

    const fn resets_round_robin(self) -> bool {
        self.0 >> 3 & 1 == 1
    }

    /// The string: every value of the three bits is one.
    const fn string(self) -> StringAssignment {
        match StringAssignment::new((self.0 & 0x7) as u8) {
            Some(string) => string,
            None => StringAssignment::Other,
        }
    }

    /// The reserved bits a Note On sets.
    const fn on_reserved(self) -> u16 {
        self.0 & Self::ON_RESERVED
    }

    /// The reserved bits a Note Off sets.
    const fn off_reserved(self) -> u16 {
        self.0 & Self::OFF_RESERVED
    }
}

/// A Note On's articulation under the Profile (M2-123 §4.1): the attribute type
/// and data of Figure 1, with the Classification, Subclass, Variation, stroke,
/// round-robin reset and string typed.
///
/// # Wire format
///
/// The attribute type is the Classification, `0x10` to `0x1F`. The 16 bits of attribute data are
/// the Subclass (bits 15 to 12), Variation (11 to 8), stroke direction (7 to 6), reserved
/// (5 to 4), reset round robin (3) and string (2 to 0). A reserved bit that is set is refused on
/// reading.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Articulation, NoteOn, subclass};
///
/// let articulation = NoteOn::new(Articulation::Shorts(subclass::Shorts::Pizzicato));
/// let attribute = articulation.to_attribute();
/// assert_eq!(NoteOn::try_from(attribute), Ok(articulation));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteOn {
    /// The Classification and Subclass.
    pub articulation: Articulation,
    /// Which of the Subclass's up to 16 Variations.
    pub variation: U4,
    /// The stroke direction. The reserved `0x3` a sender wrote is kept, so a forwarder writes it
    /// back as it was.
    pub direction: MaybeReserved<Direction>,
    /// Whether the receiver plays its first round-robin sound and restarts the sequence.
    /// Round-robin means taking turns between recorded variations of the same sound.
    pub reset_round_robin: bool,
    /// The string.
    pub string_assignment: StringAssignment,
}

impl NoteOn {
    /// The data of Figure 1 this articulation sets.
    const fn attribute_data(self) -> AttributeData {
        AttributeData(
            AttributeData::head(self.articulation.subclass(), self.variation)
                | (stroke_raw(self.direction) as u16) << 6
                | (self.reset_round_robin as u16) << 3
                | self.string_assignment.get() as u16,
        )
    }

    /// Creates an articulation with its first Variation, an automatic stroke, no
    /// round-robin reset and no string.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Articulation, NoteOn};
    ///
    /// let note = NoteOn::new(Articulation::NORMAL);
    /// assert_eq!(note.variation.get(), 0);
    /// ```
    #[must_use]
    pub const fn new(articulation: Articulation) -> Self {
        Self {
            articulation,
            variation: U4::masked(0),
            direction: MaybeReserved::Value(Direction::Automatic),
            reset_round_robin: false,
            string_assignment: StringAssignment::NoStringAssignment,
        }
    }

    /// The attribute of a Note On carrying this articulation: type `0x10` to
    /// `0x1F` and the data of Figure 1.
    ///
    /// # Examples
    ///
    /// See the example on [`NoteOn`].
    #[must_use]
    pub const fn to_attribute(self) -> Attribute {
        other_attribute(
            self.articulation.classification().attribute_type(),
            self.attribute_data().0,
        )
    }

    /// A Note On of `note` carrying this articulation.
    ///
    /// ```
    /// use tutti_ump::midi2::Velocity;
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Articulation, NoteOn, subclass};
    ///
    /// let articulation = NoteOn::new(Articulation::Shorts(subclass::Shorts::Pizzicato));
    /// let note_on = articulation.note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000));
    /// assert_eq!(NoteOn::try_from(&note_on), Ok(articulation));
    /// assert!(matches!(note_on, tutti_ump::midi2::ChannelVoice::NoteOn { .. }));
    /// ```
    #[must_use]
    pub const fn note_on(self, note: NoteNumber, velocity: Velocity) -> midi2::ChannelVoice {
        midi2::ChannelVoice::NoteOn {
            note,
            velocity,
            attribute: self.to_attribute(),
        }
    }
}

/// How a Note On's articulation declares the note ends (M2-123 §7.2), which a receiver may use
/// in place of a Note Off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeclaredEnding {
    /// The sound stops by itself, possibly before the Note Off arrives.
    StopsBeforeNoteOff,
    /// The end of the note is a transition to the following note, as in Legato.
    TransitionsToFollowingNote,
    /// The note ends in a pitch fall (Pitch Fall End, §5.2.6).
    PitchFall,
    /// The note ends in a pitch rise (Pitch Rise End, §5.2.6).
    PitchRise,
}

/// How a note ends, the Subclass of a Note Off (M2-123 §7.1, Table 17). The
/// values `0x5` to `0xF` are reserved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum NoteOffSubclass {
    /// `0x0`: no Note Off sample.
    #[wire(0x0)]
    NoNoteOffSample,
    /// `0x1`: a soft ending.
    #[wire(0x1)]
    SoftEnding,
    /// `0x2`: a hard ending.
    #[wire(0x2)]
    HardEnding,
    /// `0x3`: the pitch goes up, as in a doit.
    #[wire(0x3)]
    PitchRise,
    /// `0x4`: a pitch fall.
    #[wire(0x4)]
    PitchFall,
}

impl TryFrom<Attribute> for NoteOn {
    type Error = Error;

    /// Reads the articulation that a Note On attribute carries.
    ///
    /// # Errors
    ///
    /// [`Error`] when the attribute type is not an articulation's,
    /// or names a reserved Classification or Subclass, or sets a reserved bit; a
    /// reserved stroke is kept in [`NoteOn::direction`].
    fn try_from(attribute: Attribute) -> Result<Self, Error> {
        let (kind, data) = attribute.wire_parts();
        let classification = Classification::try_from(kind)?;
        let data = AttributeData(data);
        let articulation = Articulation::from_parts(classification, data.subclass())?;
        let stroke = data.stroke();
        match data.on_reserved() {
            0 => Ok(Self {
                articulation,
                variation: data.variation(),
                direction: stroke,
                reset_round_robin: data.resets_round_robin(),
                string_assignment: data.string(),
            }),
            bits => Err(Error::ReservedBits(bits)),
        }
    }
}

impl TryFrom<&midi2::ChannelVoice> for NoteOn {
    type Error = Error;

    /// Reads the articulation of a Note On.
    ///
    /// # Errors
    ///
    /// [`Error::NotANoteOn`] for a message that is not a Note On,
    /// and the errors of `NoteOn`'s `TryFrom<Attribute>`.
    fn try_from(message: &midi2::ChannelVoice) -> Result<Self, Error> {
        match message {
            midi2::ChannelVoice::NoteOn { attribute, .. } => Self::try_from(*attribute),
            _ => Err(Error::NotANoteOn),
        }
    }
}

/// How a note ends, as a Note Off carries it (M2-123 section 7.1, Figure 2).
///
/// The time the note takes to fade, the *release time*, is the Note Off's velocity.
///
/// # Examples
///
/// See [`NoteOff::from_note_off`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteOff {
    /// How the note ends.
    pub subclass: NoteOffSubclass,
    /// Which of the ending's up to 16 Variations.
    pub variation: U4,
    /// Which string's note ends.
    pub string_assignment: StringAssignment,
}

impl NoteOff {
    /// The data of Figure 1 this articulation sets.
    const fn attribute_data(self) -> AttributeData {
        AttributeData(
            AttributeData::head(U4::masked(self.subclass.get()), self.variation)
                | self.string_assignment.get() as u16,
        )
    }

    /// The release time of `0x0000`, the receiver's longest release (M2-123 section 7.1): the
    /// Note Off's 16-bit velocity carries the release time.
    pub const LONGEST_RELEASE: Velocity = Velocity::MIN;

    /// The release time of `0x8000`, the natural release of the chosen sound, and what a sender
    /// that cannot vary the release time sends (M2-123 section 7.1). The receiver applies the
    /// release time only when it declared Note Off velocity support in its Profile Details
    /// reply.
    pub const DEFAULT_RELEASE: Velocity = Velocity::DEFAULT_RELEASE;

    /// The release time of `0xFFFF`, an immediate release (M2-123 section 7.1). Every value
    /// between the anchors is a release time the receiver orders.
    pub const SHORTEST_RELEASE: Velocity = Velocity::new(0xFFFF);

    /// The attribute type of a Note Off that carries the Profile's fields
    /// (M2-123 Table 16).
    pub const ATTRIBUTE_TYPE: u8 = 0x10;

    /// The attribute of a Note Off carrying this articulation.
    ///
    /// # Examples
    ///
    /// See the example on [`from_note_off`](Self::from_note_off).
    #[must_use]
    pub const fn to_attribute(self) -> Attribute {
        other_attribute(Self::ATTRIBUTE_TYPE, self.attribute_data().0)
    }

    /// A Note Off of `note` with release time `release` carrying this articulation.
    ///
    /// # Examples
    ///
    /// See the example on [`from_note_off`](Self::from_note_off).
    #[must_use]
    pub const fn note_off(self, note: NoteNumber, release: Velocity) -> midi2::ChannelVoice {
        midi2::ChannelVoice::NoteOff {
            note,
            velocity: release,
            attribute: self.to_attribute(),
        }
    }

    /// Reads the articulation and release time of a Note Off.
    ///
    /// # Errors
    ///
    /// [`Error::NotANoteOff`] for a message that is not a Note Off,
    /// and the errors of `NoteOff`'s `TryFrom<Attribute>`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{NoteOff, NoteOffSubclass, StringAssignment};
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_midi1::data_types::U4;
    ///
    /// let off = NoteOff {
    ///     subclass: NoteOffSubclass::SoftEnding,
    ///     variation: U4::masked(0),
    ///     string_assignment: StringAssignment::First,
    /// };
    /// let message = off.note_off(NoteNumber::new(60).unwrap(), NoteOff::DEFAULT_RELEASE);
    /// assert_eq!(
    ///     NoteOff::from_note_off(&message),
    ///     Ok((off, NoteOff::DEFAULT_RELEASE))
    /// );
    /// ```
    pub fn from_note_off(message: &midi2::ChannelVoice) -> Result<(Self, Velocity), Error> {
        match message {
            midi2::ChannelVoice::NoteOff {
                velocity,
                attribute,
                ..
            } => Ok((Self::try_from(*attribute)?, *velocity)),
            _ => Err(Error::NotANoteOff),
        }
    }
}

impl TryFrom<Attribute> for NoteOff {
    type Error = Error;

    /// Reads the articulation that a Note Off attribute carries.
    ///
    /// # Errors
    ///
    /// [`Error`] when the attribute type is not `0x10`, the Subclass
    /// is reserved, or a reserved bit is set.
    fn try_from(attribute: Attribute) -> Result<Self, Error> {
        let (kind, data) = attribute.wire_parts();
        if kind != NoteOff::ATTRIBUTE_TYPE {
            return Err(Error::NotAnArticulation(kind));
        }
        let data = AttributeData(data);
        let ending = NoteOffSubclass::new(data.subclass().get())
            .ok_or(Error::ReservedEnding(data.subclass()))?;
        match data.off_reserved() {
            0 => Ok(Self {
                subclass: ending,
                variation: data.variation(),
                string_assignment: data.string(),
            }),
            bits => Err(Error::ReservedBits(bits)),
        }
    }
}
