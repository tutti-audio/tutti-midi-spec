//! The Subclasses of the eight Classifications `0x10` to `0x17` (M2-123 §5.2, Tables 8 to 15).

use tutti_midi_derive::WireEnum;
use tutti_ump::U4;

/// The Subclasses of Classification `0x10`, Core Sounds - Sustains and
/// Strikes (M2-123 §5.2.1, Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum CoreSound {
    /// `0x0`: Normal Sustains and Strikes, part 1. With part 2 it holds up
    /// to 32 Variations of the default sound.
    #[wire(0x0)]
    NormalPart1,
    /// `0x1`: Normal Sustains and Strikes, part 2.
    #[wire(0x1)]
    NormalPart2,
    /// `0x2`: Legato and Legato Slurred.
    #[wire(0x2)]
    Legato,
    /// `0x3`: Molto Legato.
    #[wire(0x3)]
    MoltoLegato,
    /// `0x4`: Glissando.
    #[wire(0x4)]
    Glissando,
    /// `0x5`: Detache.
    #[wire(0x5)]
    Detache,
    /// `0x6`: Marcato.
    #[wire(0x6)]
    Marcato,
    /// `0x7`: Martele.
    #[wire(0x7)]
    Martele,
    /// `0x8`: Senza Vibrato.
    #[wire(0x8)]
    SenzaVibrato,
    /// `0x9`: Con Vibrato.
    #[wire(0x9)]
    ConVibrato,
    /// `0xA`: Synchronized Vibrato.
    #[wire(0xA)]
    SynchronizedVibrato,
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
        U4::masked(self.get())
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        Self::new(subclass.get())
    }
}

/// The Subclasses of Classification `0x11`, Staccatos and Shorts (M2-123
/// §5.2.2, Table 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ShortSound {
    /// `0x0`: Normal Staccato Off String.
    #[wire(0x0)]
    NormalStaccatoOffString,
    /// `0x1`: Normal Staccato On String.
    #[wire(0x1)]
    NormalStaccatoOnString,
    /// `0x2`: Slurred Staccato.
    #[wire(0x2)]
    SlurredStaccato,
    /// `0x3`: Accented Staccato.
    #[wire(0x3)]
    AccentedStaccato,
    /// `0x4`: Staccatissimo.
    #[wire(0x4)]
    Staccatissimo,
    /// `0x5`: Spiccato.
    #[wire(0x5)]
    Spiccato,
    /// `0x6`: Sautille.
    #[wire(0x6)]
    Sautille,
    /// `0x7`: Martellato.
    #[wire(0x7)]
    Martellato,
    /// `0x8`: Long Staccato.
    #[wire(0x8)]
    LongStaccato,
    /// `0x9`: Portato.
    #[wire(0x9)]
    Portato,
    /// `0xA`: Pizzicato.
    #[wire(0xA)]
    Pizzicato,
    /// `0xB`: Bartok Pizzicato.
    #[wire(0xB)]
    BartokPizzicato,
    /// `0xC`: Col Legno Battuto.
    #[wire(0xC)]
    ColLegnoBattuto,
    /// `0xD`: Col Legno Gestrichen.
    #[wire(0xD)]
    ColLegnoGestrichen,
    /// `0xE`: String Hand Tap.
    #[wire(0xE)]
    StringHandTap,
    /// `0xF`: Jete.
    #[wire(0xF)]
    Jete,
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
        U4::masked(self.get())
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        Self::new(subclass.get())
    }
}

/// The Subclasses of Classification `0x12`, Same Note Trills/Repeats
/// (M2-123 §5.2.3, Table 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum SameNoteSound {
    /// `0x0`: Tremolo or Flutter Tongue.
    #[wire(0x0)]
    Tremolo,
    /// `0x1`: Growl or Razz.
    #[wire(0x1)]
    Growl,
    /// `0x2`: Other Coloristic Tremolo.
    #[wire(0x2)]
    OtherColoristicTremolo,
    /// `0x3`: One Note Trills.
    #[wire(0x3)]
    OneNoteTrill,
    /// `0x4`: 2 Repeats.
    #[wire(0x4)]
    Repeats2,
    /// `0x5`: 3 Repeats.
    #[wire(0x5)]
    Repeats3,
    /// `0x6`: 4 Repeats.
    #[wire(0x6)]
    Repeats4,
    /// `0x7`: 5 Repeats.
    #[wire(0x7)]
    Repeats5,
    /// `0x8`: 6 Repeats.
    #[wire(0x8)]
    Repeats6,
    /// `0x9`: Faster Repeats.
    #[wire(0x9)]
    FasterRepeats,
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
        U4::masked(self.get())
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        Self::new(subclass.get())
    }
}

/// The Subclasses of Classification `0x13`, Intervallic Trills (M2-123
/// §5.2.4, Table 11): the interval the trill alternates over, and for the
/// two smallest whether it starts on the root (Classical) or the note above
/// (Baroque).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum IntervallicTrill {
    /// `0x0`: Half Step (Classical).
    #[wire(0x0)]
    HalfStepClassical,
    /// `0x1`: Half Step (Baroque).
    #[wire(0x1)]
    HalfStepBaroque,
    /// `0x2`: Whole Step (Classical).
    #[wire(0x2)]
    WholeStepClassical,
    /// `0x3`: Whole Step (Baroque).
    #[wire(0x3)]
    WholeStepBaroque,
    /// `0x4`: Minor 3rd.
    #[wire(0x4)]
    MinorThird,
    /// `0x5`: Major 3rd.
    #[wire(0x5)]
    MajorThird,
    /// `0x6`: Perfect 4th.
    #[wire(0x6)]
    PerfectFourth,
    /// `0x7`: Tritone.
    #[wire(0x7)]
    Tritone,
    /// `0x8`: Perfect 5th.
    #[wire(0x8)]
    PerfectFifth,
    /// `0x9`: Minor 6th.
    #[wire(0x9)]
    MinorSixth,
    /// `0xA`: Major 6th.
    #[wire(0xA)]
    MajorSixth,
    /// `0xB`: Minor 7th.
    #[wire(0xB)]
    MinorSeventh,
    /// `0xC`: Major 7th.
    #[wire(0xC)]
    MajorSeventh,
    /// `0xD`: Octave.
    #[wire(0xD)]
    Octave,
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
        U4::masked(self.get())
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        Self::new(subclass.get())
    }
}

/// The Subclasses of Classification `0x14`, Additional Colors - Sustained
/// (M2-123 §5.2.5, Table 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ColorSound {
    /// `0x0`: Harmonics, Natural.
    #[wire(0x0)]
    HarmonicsNatural,
    /// `0x1`: Harmonics, Artificial.
    #[wire(0x1)]
    HarmonicsArtificial,
    /// `0x2`: Col Legno Tratto.
    #[wire(0x2)]
    ColLegnoTratto,
    /// `0x3`: Flautando.
    #[wire(0x3)]
    Flautando,
    /// `0x4`: Polyphony, multiple octaves.
    #[wire(0x4)]
    PolyphonyOctaves,
    /// `0x5`: Polyphony, intervals, chords and so on.
    #[wire(0x5)]
    PolyphonyChords,
    /// `0x6`: Cuivre.
    #[wire(0x6)]
    Cuivre,
    /// `0x7`: Lontano.
    #[wire(0x7)]
    Lontano,
    /// `0x8`: Singing into Instrument.
    #[wire(0x8)]
    SingingIntoInstrument,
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
        U4::masked(self.get())
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        Self::new(subclass.get())
    }
}

/// The Subclasses of Classification `0x15`, Pitch and Dynamic Gestures
/// (M2-123 §5.2.6, Table 13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum GestureSound {
    /// `0x0`: Pitch Fall End.
    #[wire(0x0)]
    PitchFallEnd,
    /// `0x1`: Pitch Fall Start.
    #[wire(0x1)]
    PitchFallStart,
    /// `0x2`: Pitch Rise End.
    #[wire(0x2)]
    PitchRiseEnd,
    /// `0x3`: Pitch Rise Start.
    #[wire(0x3)]
    PitchRiseStart,
    /// `0x4`: Blue Note Down.
    #[wire(0x4)]
    BlueNoteDown,
    /// `0x5`: Blue Note Up.
    #[wire(0x5)]
    BlueNoteUp,
    /// `0x6`: Grace Notes, Classical (starts below).
    #[wire(0x6)]
    GraceNotesClassical,
    /// `0x7`: Grace Notes, Baroque (starts above).
    #[wire(0x7)]
    GraceNotesBaroque,
    /// `0x8`: Shakes.
    #[wire(0x8)]
    Shakes,
    /// `0x9`: Crescendo.
    #[wire(0x9)]
    Crescendo,
    /// `0xA`: Decrescendo.
    #[wire(0xA)]
    Decrescendo,
    /// `0xB`: Crescendo to Decrescendo.
    #[wire(0xB)]
    CrescendoDecrescendo,
    /// `0xC`: Decrescendo to Crescendo.
    #[wire(0xC)]
    DecrescendoCrescendo,
    /// `0xD`: Sfz Crescendo.
    #[wire(0xD)]
    SfzCrescendo,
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
        U4::masked(self.get())
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        Self::new(subclass.get())
    }
}

/// The Subclasses of Classification `0x16`, Scales, Runs and Arpeggios
/// (M2-123 §5.2.7, Table 14).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RunSound {
    /// `0x0`: Playable Runs.
    #[wire(0x0)]
    PlayableRuns,
    /// `0x1`: Playable Tremolos.
    #[wire(0x1)]
    PlayableTremolos,
    /// `0x2`: Playable Glissando.
    #[wire(0x2)]
    PlayableGlissando,
    /// `0x3`: Scales/Runs Major.
    #[wire(0x3)]
    Major,
    /// `0x4`: Scales/Runs Minor.
    #[wire(0x4)]
    Minor,
    /// `0x5`: Scales/Runs Dominant 7th.
    #[wire(0x5)]
    Dominant7th,
    /// `0x6`: Scales/Runs diminished (whole/half) or Other 1.
    #[wire(0x6)]
    DiminishedWholeHalf,
    /// `0x7`: Scales/Runs diminished (half/whole) or Other 2.
    #[wire(0x7)]
    DiminishedHalfWhole,
    /// `0x8`: Whole Tone Scale 1 (includes C).
    #[wire(0x8)]
    WholeToneOnC,
    /// `0x9`: Whole Tone Scale 2 (includes C sharp).
    #[wire(0x9)]
    WholeToneOnCSharp,
    /// `0xA`: Pentatonic Scale (major).
    #[wire(0xA)]
    PentatonicMajor,
    /// `0xB`: Pentatonic Scale (minor).
    #[wire(0xB)]
    PentatonicMinor,
    /// `0xC`: Lydian.
    #[wire(0xC)]
    Lydian,
    /// `0xD`: Lydian flat 7.
    #[wire(0xD)]
    LydianFlat7,
    /// `0xE`: Chromatic.
    #[wire(0xE)]
    Chromatic,
    /// `0xF`: Other Scales and Runs.
    #[wire(0xF)]
    Other,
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
        U4::masked(self.get())
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        Self::new(subclass.get())
    }
}

/// The Subclasses of Classification `0x17`, Effects and Noises (M2-123
/// §5.2.8, Table 15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum EffectSound {
    /// `0x0`: Assorted noises, Air Sound or effects, sustained.
    #[wire(0x0)]
    AssortedSustained,
    /// `0x1`: Behind the Bridge, sustained.
    #[wire(0x1)]
    BehindTheBridge,
    /// `0x2`: Random Pizz, sustained.
    #[wire(0x2)]
    RandomPizzicato,
    /// `0x3`: Harmonic Glissando.
    #[wire(0x3)]
    HarmonicGlissando,
    /// `0x4`: Random Glissando.
    #[wire(0x4)]
    RandomGlissando,
    /// `0x5`: Pizz, short.
    #[wire(0x5)]
    ShortPizzicato,
    /// `0x6`: Mechanical sounds, sustained.
    #[wire(0x6)]
    MechanicalSustained,
    /// `0x7`: Mechanical sounds, short.
    #[wire(0x7)]
    MechanicalShort,
    /// `0x8`: Finger Glide.
    #[wire(0x8)]
    FingerGlide,
    /// `0x9`: Fret Buzz or Noise.
    #[wire(0x9)]
    FretBuzz,
    /// `0xA`: Thump.
    #[wire(0xA)]
    Thump,
    /// `0xB`: Knock.
    #[wire(0xB)]
    Knock,
    /// `0xC`: Slap.
    #[wire(0xC)]
    Slap,
    /// `0xD`: Pop.
    #[wire(0xD)]
    Pop,
    /// `0xE`: Tap.
    #[wire(0xE)]
    Tap,
    /// `0xF`: Click.
    #[wire(0xF)]
    Click,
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
        U4::masked(self.get())
    }

    /// The sound of a Subclass value, or `None` when the table reserves it.
    #[must_use]
    pub const fn from_subclass(subclass: U4) -> Option<Self> {
        Self::new(subclass.get())
    }
}
