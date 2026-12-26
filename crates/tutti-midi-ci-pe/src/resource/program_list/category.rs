use tutti_midi_derive::TextEnum;

/// A category M2-107 Appendix A suggests for a Program's `category`.
///
/// A device is not limited to these: `category` takes any string (M2-107 §2.2).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::program_list::ProgramCategory;
///
/// assert_eq!(ProgramCategory::SynPad.as_str(), "SynPad");
/// assert_eq!(ProgramCategory::new("Mellow"), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum ProgramCategory {
    /// `Piano`: acoustic pianos: grand, upright, etc.
    #[text("Piano")]
    Piano,
    /// `Keys`: Keyboards other than the piano, electric ones among them.
    #[text("Keys")]
    Keys,
    /// `Organ`: Organs of every kind, and the free reeds, accordion and harmonica.
    #[text("Organ")]
    Organ,
    /// `Guitar`: Plucked strings, from guitar and banjo to shamisen and oud.
    #[text("Guitar")]
    Guitar,
    /// `Bass`: bass instruments.
    #[text("Bass")]
    Bass,
    /// `Drums`: Drum kits and other percussion without a clear pitch.
    #[text("Drums")]
    Drums,
    /// `Percussion`: Percussion that plays pitches, as a xylophone or timpani do.
    #[text("Percussion")]
    Percussion,
    /// `Vocal`: Voices, alone or in a choir, and vocoders.
    #[text("Vocal")]
    Vocal,
    /// `Strings`: The bowed and orchestral strings, one or a section.
    #[text("Strings")]
    Strings,
    /// `Brass`: Trumpet, trombone, French horn and their family.
    #[text("Brass")]
    Brass,
    /// `Winds`: The woodwinds: flutes and reeds, saxophone, duduk and shakuhachi among them.
    #[text("Winds")]
    Winds,
    /// `Ensemble`: An orchestra, or several kinds of instrument at once.
    #[text("Ensemble")]
    Ensemble,
    /// `SynBass`: synthesizer bass.
    #[text("SynBass")]
    SynBass,
    /// `SynLead`: A synthesizer voice for melodies.
    #[text("SynLead")]
    SynLead,
    /// `SynComp`: A synthesizer sound that usually starts quickly.
    #[text("SynComp")]
    SynComp,
    /// `SynPad`: A synthesizer sound that usually swells in slowly.
    #[text("SynPad")]
    SynPad,
    /// `MFX`: Effects for music, with a pitch or harmonics.
    #[text("MFX")]
    Mfx,
    /// `SFX`: Sound effects, with no pitch or harmonic structure.
    #[text("SFX")]
    Sfx,
    /// `Other`: the table gives it no note.
    #[text("Other")]
    Other,
}

impl ProgramCategory {
    /// Returns the note M2-107 Appendix A gives the category, or `None` for `Other`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::program_list::ProgramCategory;
    ///
    /// assert_eq!(ProgramCategory::Bass.note(), Some("bass instruments"));
    /// assert_eq!(ProgramCategory::Other.note(), None);
    /// ```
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
            Self::Mfx => "musical effects, pitched/harmonic",
            Self::Sfx => "sound effects, non-pitched/anharmonic",
            Self::Other => return None,
        })
    }
}
