use tutti_midi_ci::UnlistedTextError;
use tutti_midi_derive::TextEnum;

/// A category M2-107 Appendix A suggests for the `category` property of a Program.
/// A device is not limited to them: `category` holds any string, and a device may
/// define its own (M2-107 §2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
#[text_enum(error = UnlistedTextError)]
pub enum ProgramCategory {
    /// `Piano`: acoustic pianos: grand, upright, etc.
    #[text("Piano")]
    Piano,
    /// `Keys`: clavinet, harpsichord, electric pianos.
    #[text("Keys")]
    Keys,
    /// `Organ`: including reed organs, accordion, and harmonica.
    #[text("Organ")]
    Organ,
    /// `Guitar`: plucked: guitar, mandolin, banjo, shamisen, oud, etc.
    #[text("Guitar")]
    Guitar,
    /// `Bass`: bass instruments.
    #[text("Bass")]
    Bass,
    /// `Drums`: drums and percussive instruments, generally with no distinct pitch.
    #[text("Drums")]
    Drums,
    /// `Percussion`: pitched such as xylophone and tympani.
    #[text("Percussion")]
    Percussion,
    /// `Vocal`: includes single, choir, vocoder.
    #[text("Vocal")]
    Vocal,
    /// `Strings`: orchestral strings and bowed instruments, solo and ensemble.
    #[text("Strings")]
    Strings,
    /// `Brass`: brass instruments including trumpets, trombones, french horn, etc.
    #[text("Brass")]
    Brass,
    /// `Winds`: woodwinds including sax, clarinet, oboe, flute, duduk, shakuhachi, etc.
    #[text("Winds")]
    Winds,
    /// `Ensemble`: full orchestra or combination of multiple instrument types.
    #[text("Ensemble")]
    Ensemble,
    /// `SynBass`: synthesizer bass.
    #[text("SynBass")]
    SynBass,
    /// `SynLead`: melodic synthesizer.
    #[text("SynLead")]
    SynLead,
    /// `SynComp`: typically has a fast attack.
    #[text("SynComp")]
    SynComp,
    /// `SynPad`: typically has a slow attack.
    #[text("SynPad")]
    SynPad,
    /// `MFX`: musical effects, pitched/harmonic.
    #[text("MFX")]
    MusicalEffects,
    /// `SFX`: sound effects, non-pitched/anharmonic.
    #[text("SFX")]
    SoundEffects,
    /// `Other`: the table gives it no note.
    #[text("Other")]
    Other,
}

impl ProgramCategory {
    /// Every suggested category, in the order of M2-107 Appendix A.
    pub const ALL: [Self; 19] = [
        Self::Piano,
        Self::Keys,
        Self::Organ,
        Self::Guitar,
        Self::Bass,
        Self::Drums,
        Self::Percussion,
        Self::Vocal,
        Self::Strings,
        Self::Brass,
        Self::Winds,
        Self::Ensemble,
        Self::SynBass,
        Self::SynLead,
        Self::SynComp,
        Self::SynPad,
        Self::MusicalEffects,
        Self::SoundEffects,
        Self::Other,
    ];

    /// The note M2-107 Appendix A gives the category, or `None` for `Other`, which has
    /// none.
    #[must_use]
    pub const fn note(self) -> Option<&'static str> {
        Some(match self {
            Self::Piano => "acoustic pianos: grand, upright, etc.",
            Self::Keys => "clavinet, harpsichord, electric pianos",
            Self::Organ => "including reed organs, accordion, and harmonica",
            Self::Guitar => "plucked : guitar, mandolin, banjo, shamisen, oud, etc.",
            Self::Bass => "bass instruments",
            Self::Drums => "drums and percussive instruments, generally with no distinct pitch",
            Self::Percussion => "pitched such as xylophone and tympani",
            Self::Vocal => "includes single, choir, vocoder",
            Self::Strings => "orchestral strings and bowed instruments, solo and ensemble",
            Self::Brass => "brass instruments including trumpets, trombones, french horn, etc.",
            Self::Winds => {
                "woodwinds including sax, clarinet, oboe, flute, duduk, shakuhachi, etc."
            }
            Self::Ensemble => "full orchestra or combination of multiple instrument types",
            Self::SynBass => "synthesizer bass",
            Self::SynLead => "melodic synthesizer",
            Self::SynComp => "typically has a fast attack",
            Self::SynPad => "typically has a slow attack",
            Self::MusicalEffects => "musical effects, pitched/harmonic",
            Self::SoundEffects => "sound effects, non-pitched/anharmonic",
            Self::Other => return None,
        })
    }
}
