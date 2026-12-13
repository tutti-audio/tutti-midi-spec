//! The Subclasses of the eight Classifications `0x10` to `0x17` (M2-123 §5.2, Tables 8 to 15).

use tutti_ump::U4;

/// The Subclasses of Classification `0x10`, Core Sounds - Sustains and
/// Strikes (M2-123 §5.2.1, Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CoreSound {
    /// `0x0`: Normal Sustains and Strikes, part 1. With part 2 it holds up
    /// to 32 Variations of the default sound.
    NormalPart1 = 0x0,
    /// `0x1`: Normal Sustains and Strikes, part 2.
    NormalPart2 = 0x1,
    /// `0x2`: Legato and Legato Slurred.
    Legato = 0x2,
    /// `0x3`: Molto Legato.
    MoltoLegato = 0x3,
    /// `0x4`: Glissando.
    Glissando = 0x4,
    /// `0x5`: Detache.
    Detache = 0x5,
    /// `0x6`: Marcato.
    Marcato = 0x6,
    /// `0x7`: Martele.
    Martele = 0x7,
    /// `0x8`: Senza Vibrato.
    SenzaVibrato = 0x8,
    /// `0x9`: Con Vibrato.
    ConVibrato = 0x9,
    /// `0xA`: Synchronized Vibrato.
    SynchronizedVibrato = 0xA,
}

impl CoreSound {
    /// Every Subclass, in the order of its value.
    pub const ALL: &'static [Self] = &[
        Self::NormalPart1,
        Self::NormalPart2,
        Self::Legato,
        Self::MoltoLegato,
        Self::Glissando,
        Self::Detache,
        Self::Marcato,
        Self::Martele,
        Self::SenzaVibrato,
        Self::ConVibrato,
        Self::SynchronizedVibrato,
    ];

    /// The 4-bit Subclass value.
    #[must_use]
    pub const fn subclass(self) -> U4 {
        U4::masked(self as u8)
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        let index = subclass.get() as usize;
        if index < Self::ALL.len() {
            Some(Self::ALL[index])
        } else {
            None
        }
    }
}

/// The Subclasses of Classification `0x11`, Staccatos and Shorts (M2-123
/// §5.2.2, Table 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ShortSound {
    /// `0x0`: Normal Staccato Off String.
    NormalStaccatoOffString = 0x0,
    /// `0x1`: Normal Staccato On String.
    NormalStaccatoOnString = 0x1,
    /// `0x2`: Slurred Staccato.
    SlurredStaccato = 0x2,
    /// `0x3`: Accented Staccato.
    AccentedStaccato = 0x3,
    /// `0x4`: Staccatissimo.
    Staccatissimo = 0x4,
    /// `0x5`: Spiccato.
    Spiccato = 0x5,
    /// `0x6`: Sautille.
    Sautille = 0x6,
    /// `0x7`: Martellato.
    Martellato = 0x7,
    /// `0x8`: Long Staccato.
    LongStaccato = 0x8,
    /// `0x9`: Portato.
    Portato = 0x9,
    /// `0xA`: Pizzicato.
    Pizzicato = 0xA,
    /// `0xB`: Bartok Pizzicato.
    BartokPizzicato = 0xB,
    /// `0xC`: Col Legno Battuto.
    ColLegnoBattuto = 0xC,
    /// `0xD`: Col Legno Gestrichen.
    ColLegnoGestrichen = 0xD,
    /// `0xE`: String Hand Tap.
    StringHandTap = 0xE,
    /// `0xF`: Jete.
    Jete = 0xF,
}

impl ShortSound {
    /// Every Subclass, in the order of its value.
    pub const ALL: &'static [Self] = &[
        Self::NormalStaccatoOffString,
        Self::NormalStaccatoOnString,
        Self::SlurredStaccato,
        Self::AccentedStaccato,
        Self::Staccatissimo,
        Self::Spiccato,
        Self::Sautille,
        Self::Martellato,
        Self::LongStaccato,
        Self::Portato,
        Self::Pizzicato,
        Self::BartokPizzicato,
        Self::ColLegnoBattuto,
        Self::ColLegnoGestrichen,
        Self::StringHandTap,
        Self::Jete,
    ];

    /// The 4-bit Subclass value.
    #[must_use]
    pub const fn subclass(self) -> U4 {
        U4::masked(self as u8)
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        let index = subclass.get() as usize;
        if index < Self::ALL.len() {
            Some(Self::ALL[index])
        } else {
            None
        }
    }
}

/// The Subclasses of Classification `0x12`, Same Note Trills/Repeats
/// (M2-123 §5.2.3, Table 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SameNoteSound {
    /// `0x0`: Tremolo or Flutter Tongue.
    Tremolo = 0x0,
    /// `0x1`: Growl or Razz.
    Growl = 0x1,
    /// `0x2`: Other Coloristic Tremolo.
    OtherColoristicTremolo = 0x2,
    /// `0x3`: One Note Trills.
    OneNoteTrill = 0x3,
    /// `0x4`: 2 Repeats.
    Repeats2 = 0x4,
    /// `0x5`: 3 Repeats.
    Repeats3 = 0x5,
    /// `0x6`: 4 Repeats.
    Repeats4 = 0x6,
    /// `0x7`: 5 Repeats.
    Repeats5 = 0x7,
    /// `0x8`: 6 Repeats.
    Repeats6 = 0x8,
    /// `0x9`: Faster Repeats.
    FasterRepeats = 0x9,
}

impl SameNoteSound {
    /// Every Subclass, in the order of its value.
    pub const ALL: &'static [Self] = &[
        Self::Tremolo,
        Self::Growl,
        Self::OtherColoristicTremolo,
        Self::OneNoteTrill,
        Self::Repeats2,
        Self::Repeats3,
        Self::Repeats4,
        Self::Repeats5,
        Self::Repeats6,
        Self::FasterRepeats,
    ];

    /// The 4-bit Subclass value.
    #[must_use]
    pub const fn subclass(self) -> U4 {
        U4::masked(self as u8)
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        let index = subclass.get() as usize;
        if index < Self::ALL.len() {
            Some(Self::ALL[index])
        } else {
            None
        }
    }
}

/// The Subclasses of Classification `0x13`, Intervallic Trills (M2-123
/// §5.2.4, Table 11): the interval the trill alternates over, and for the
/// two smallest whether it starts on the root (Classical) or the note above
/// (Baroque).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum IntervallicTrill {
    /// `0x0`: Half Step (Classical).
    HalfStepClassical = 0x0,
    /// `0x1`: Half Step (Baroque).
    HalfStepBaroque = 0x1,
    /// `0x2`: Whole Step (Classical).
    WholeStepClassical = 0x2,
    /// `0x3`: Whole Step (Baroque).
    WholeStepBaroque = 0x3,
    /// `0x4`: Minor 3rd.
    MinorThird = 0x4,
    /// `0x5`: Major 3rd.
    MajorThird = 0x5,
    /// `0x6`: Perfect 4th.
    PerfectFourth = 0x6,
    /// `0x7`: Tritone.
    Tritone = 0x7,
    /// `0x8`: Perfect 5th.
    PerfectFifth = 0x8,
    /// `0x9`: Minor 6th.
    MinorSixth = 0x9,
    /// `0xA`: Major 6th.
    MajorSixth = 0xA,
    /// `0xB`: Minor 7th.
    MinorSeventh = 0xB,
    /// `0xC`: Major 7th.
    MajorSeventh = 0xC,
    /// `0xD`: Octave.
    Octave = 0xD,
}

impl IntervallicTrill {
    /// Every Subclass, in the order of its value.
    pub const ALL: &'static [Self] = &[
        Self::HalfStepClassical,
        Self::HalfStepBaroque,
        Self::WholeStepClassical,
        Self::WholeStepBaroque,
        Self::MinorThird,
        Self::MajorThird,
        Self::PerfectFourth,
        Self::Tritone,
        Self::PerfectFifth,
        Self::MinorSixth,
        Self::MajorSixth,
        Self::MinorSeventh,
        Self::MajorSeventh,
        Self::Octave,
    ];

    /// The 4-bit Subclass value.
    #[must_use]
    pub const fn subclass(self) -> U4 {
        U4::masked(self as u8)
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        let index = subclass.get() as usize;
        if index < Self::ALL.len() {
            Some(Self::ALL[index])
        } else {
            None
        }
    }
}

/// The Subclasses of Classification `0x14`, Additional Colors - Sustained
/// (M2-123 §5.2.5, Table 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ColorSound {
    /// `0x0`: Harmonics, Natural.
    HarmonicsNatural = 0x0,
    /// `0x1`: Harmonics, Artificial.
    HarmonicsArtificial = 0x1,
    /// `0x2`: Col Legno Tratto.
    ColLegnoTratto = 0x2,
    /// `0x3`: Flautando.
    Flautando = 0x3,
    /// `0x4`: Polyphony, multiple octaves.
    PolyphonyOctaves = 0x4,
    /// `0x5`: Polyphony, intervals, chords and so on.
    PolyphonyChords = 0x5,
    /// `0x6`: Cuivre.
    Cuivre = 0x6,
    /// `0x7`: Lontano.
    Lontano = 0x7,
    /// `0x8`: Singing into Instrument.
    SingingIntoInstrument = 0x8,
}

impl ColorSound {
    /// Every Subclass, in the order of its value.
    pub const ALL: &'static [Self] = &[
        Self::HarmonicsNatural,
        Self::HarmonicsArtificial,
        Self::ColLegnoTratto,
        Self::Flautando,
        Self::PolyphonyOctaves,
        Self::PolyphonyChords,
        Self::Cuivre,
        Self::Lontano,
        Self::SingingIntoInstrument,
    ];

    /// The 4-bit Subclass value.
    #[must_use]
    pub const fn subclass(self) -> U4 {
        U4::masked(self as u8)
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        let index = subclass.get() as usize;
        if index < Self::ALL.len() {
            Some(Self::ALL[index])
        } else {
            None
        }
    }
}

/// The Subclasses of Classification `0x15`, Pitch and Dynamic Gestures
/// (M2-123 §5.2.6, Table 13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GestureSound {
    /// `0x0`: Pitch Fall End.
    PitchFallEnd = 0x0,
    /// `0x1`: Pitch Fall Start.
    PitchFallStart = 0x1,
    /// `0x2`: Pitch Rise End.
    PitchRiseEnd = 0x2,
    /// `0x3`: Pitch Rise Start.
    PitchRiseStart = 0x3,
    /// `0x4`: Blue Note Down.
    BlueNoteDown = 0x4,
    /// `0x5`: Blue Note Up.
    BlueNoteUp = 0x5,
    /// `0x6`: Grace Notes, Classical (starts below).
    GraceNotesClassical = 0x6,
    /// `0x7`: Grace Notes, Baroque (starts above).
    GraceNotesBaroque = 0x7,
    /// `0x8`: Shakes.
    Shakes = 0x8,
    /// `0x9`: Crescendo.
    Crescendo = 0x9,
    /// `0xA`: Decrescendo.
    Decrescendo = 0xA,
    /// `0xB`: Crescendo to Decrescendo.
    CrescendoDecrescendo = 0xB,
    /// `0xC`: Decrescendo to Crescendo.
    DecrescendoCrescendo = 0xC,
    /// `0xD`: Sfz Crescendo.
    SfzCrescendo = 0xD,
}

impl GestureSound {
    /// Every Subclass, in the order of its value.
    pub const ALL: &'static [Self] = &[
        Self::PitchFallEnd,
        Self::PitchFallStart,
        Self::PitchRiseEnd,
        Self::PitchRiseStart,
        Self::BlueNoteDown,
        Self::BlueNoteUp,
        Self::GraceNotesClassical,
        Self::GraceNotesBaroque,
        Self::Shakes,
        Self::Crescendo,
        Self::Decrescendo,
        Self::CrescendoDecrescendo,
        Self::DecrescendoCrescendo,
        Self::SfzCrescendo,
    ];

    /// The 4-bit Subclass value.
    #[must_use]
    pub const fn subclass(self) -> U4 {
        U4::masked(self as u8)
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        let index = subclass.get() as usize;
        if index < Self::ALL.len() {
            Some(Self::ALL[index])
        } else {
            None
        }
    }
}

/// The Subclasses of Classification `0x16`, Scales, Runs and Arpeggios
/// (M2-123 §5.2.7, Table 14).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RunSound {
    /// `0x0`: Playable Runs.
    PlayableRuns = 0x0,
    /// `0x1`: Playable Tremolos.
    PlayableTremolos = 0x1,
    /// `0x2`: Playable Glissando.
    PlayableGlissando = 0x2,
    /// `0x3`: Scales/Runs Major.
    Major = 0x3,
    /// `0x4`: Scales/Runs Minor.
    Minor = 0x4,
    /// `0x5`: Scales/Runs Dominant 7th.
    Dominant7th = 0x5,
    /// `0x6`: Scales/Runs diminished (whole/half) or Other 1.
    DiminishedWholeHalf = 0x6,
    /// `0x7`: Scales/Runs diminished (half/whole) or Other 2.
    DiminishedHalfWhole = 0x7,
    /// `0x8`: Whole Tone Scale 1 (includes C).
    WholeToneOnC = 0x8,
    /// `0x9`: Whole Tone Scale 2 (includes C sharp).
    WholeToneOnCSharp = 0x9,
    /// `0xA`: Pentatonic Scale (major).
    PentatonicMajor = 0xA,
    /// `0xB`: Pentatonic Scale (minor).
    PentatonicMinor = 0xB,
    /// `0xC`: Lydian.
    Lydian = 0xC,
    /// `0xD`: Lydian flat 7.
    LydianFlat7 = 0xD,
    /// `0xE`: Chromatic.
    Chromatic = 0xE,
    /// `0xF`: Other Scales and Runs.
    Other = 0xF,
}

impl RunSound {
    /// Every Subclass, in the order of its value.
    pub const ALL: &'static [Self] = &[
        Self::PlayableRuns,
        Self::PlayableTremolos,
        Self::PlayableGlissando,
        Self::Major,
        Self::Minor,
        Self::Dominant7th,
        Self::DiminishedWholeHalf,
        Self::DiminishedHalfWhole,
        Self::WholeToneOnC,
        Self::WholeToneOnCSharp,
        Self::PentatonicMajor,
        Self::PentatonicMinor,
        Self::Lydian,
        Self::LydianFlat7,
        Self::Chromatic,
        Self::Other,
    ];

    /// The 4-bit Subclass value.
    #[must_use]
    pub const fn subclass(self) -> U4 {
        U4::masked(self as u8)
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        let index = subclass.get() as usize;
        if index < Self::ALL.len() {
            Some(Self::ALL[index])
        } else {
            None
        }
    }
}

/// The Subclasses of Classification `0x17`, Effects and Noises (M2-123
/// §5.2.8, Table 15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EffectSound {
    /// `0x0`: Assorted noises, Air Sound or effects, sustained.
    AssortedSustained = 0x0,
    /// `0x1`: Behind the Bridge, sustained.
    BehindTheBridge = 0x1,
    /// `0x2`: Random Pizz, sustained.
    RandomPizzicato = 0x2,
    /// `0x3`: Harmonic Glissando.
    HarmonicGlissando = 0x3,
    /// `0x4`: Random Glissando.
    RandomGlissando = 0x4,
    /// `0x5`: Pizz, short.
    ShortPizzicato = 0x5,
    /// `0x6`: Mechanical sounds, sustained.
    MechanicalSustained = 0x6,
    /// `0x7`: Mechanical sounds, short.
    MechanicalShort = 0x7,
    /// `0x8`: Finger Glide.
    FingerGlide = 0x8,
    /// `0x9`: Fret Buzz or Noise.
    FretBuzz = 0x9,
    /// `0xA`: Thump.
    Thump = 0xA,
    /// `0xB`: Knock.
    Knock = 0xB,
    /// `0xC`: Slap.
    Slap = 0xC,
    /// `0xD`: Pop.
    Pop = 0xD,
    /// `0xE`: Tap.
    Tap = 0xE,
    /// `0xF`: Click.
    Click = 0xF,
}

impl EffectSound {
    /// Every Subclass, in the order of its value.
    pub const ALL: &'static [Self] = &[
        Self::AssortedSustained,
        Self::BehindTheBridge,
        Self::RandomPizzicato,
        Self::HarmonicGlissando,
        Self::RandomGlissando,
        Self::ShortPizzicato,
        Self::MechanicalSustained,
        Self::MechanicalShort,
        Self::FingerGlide,
        Self::FretBuzz,
        Self::Thump,
        Self::Knock,
        Self::Slap,
        Self::Pop,
        Self::Tap,
        Self::Click,
    ];

    /// The 4-bit Subclass value.
    #[must_use]
    pub const fn subclass(self) -> U4 {
        U4::masked(self as u8)
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        let index = subclass.get() as usize;
        if index < Self::ALL.len() {
            Some(Self::ALL[index])
        } else {
            None
        }
    }
}
