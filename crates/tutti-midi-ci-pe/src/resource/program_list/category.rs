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
    Mfx,
    /// `SFX`: sound effects, non-pitched/anharmonic.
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
