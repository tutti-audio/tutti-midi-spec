//! The sounds a program number picks in General MIDI, on every channel but a Rhythm Channel.
//!
//! General MIDI System Level 1 gives each of the 128 program numbers a sound (RP-003, Table 2)
//! and sorts them into 16 instrument groups of 8 (Table 1). A Program Change counts from 0, one
//! less than the specification's program number. Which sample or synthesis plays a sound is the
//! synthesizer's.
//!
//! # Examples
//!
//! ```
//! use tutti_general_midi::program::{InstrumentGroup, Sound};
//! use tutti_midi1::U7;
//!
//! let sound = Sound::from(U7::new(40).unwrap());
//! assert_eq!((sound, sound.name()), (Sound::Violin, "Violin"));
//! assert_eq!(sound.instrument_group(), InstrumentGroup::Strings);
//! ```

use tutti_midi1::U7;

/// One of the 128 sounds, in order of program number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sound {
    /// Program number 0, 1 in the specification: Acoustic Grand Piano.
    AcousticGrandPiano,
    /// Program number 1, 2 in the specification: Bright Acoustic Piano.
    BrightAcousticPiano,
    /// Program number 2, 3 in the specification: Electric Grand Piano.
    ElectricGrandPiano,
    /// Program number 3, 4 in the specification: Honky-tonk Piano.
    HonkyTonkPiano,
    /// Program number 4, 5 in the specification: Electric Piano 1.
    ElectricPiano1,
    /// Program number 5, 6 in the specification: Electric Piano 2.
    ElectricPiano2,
    /// Program number 6, 7 in the specification: Harpsichord.
    Harpsichord,
    /// Program number 7, 8 in the specification: Clavi.
    Clavi,
    /// Program number 8, 9 in the specification: Celesta.
    Celesta,
    /// Program number 9, 10 in the specification: Glockenspiel.
    Glockenspiel,
    /// Program number 10, 11 in the specification: Music Box.
    MusicBox,
    /// Program number 11, 12 in the specification: Vibraphone.
    Vibraphone,
    /// Program number 12, 13 in the specification: Marimba.
    Marimba,
    /// Program number 13, 14 in the specification: Xylophone.
    Xylophone,
    /// Program number 14, 15 in the specification: Tubular Bells.
    TubularBells,
    /// Program number 15, 16 in the specification: Dulcimer.
    Dulcimer,
    /// Program number 16, 17 in the specification: Drawbar Organ.
    DrawbarOrgan,
    /// Program number 17, 18 in the specification: Percussive Organ.
    PercussiveOrgan,
    /// Program number 18, 19 in the specification: Rock Organ.
    RockOrgan,
    /// Program number 19, 20 in the specification: Church Organ.
    ChurchOrgan,
    /// Program number 20, 21 in the specification: Reed Organ.
    ReedOrgan,
    /// Program number 21, 22 in the specification: Accordion.
    Accordion,
    /// Program number 22, 23 in the specification: Harmonica.
    Harmonica,
    /// Program number 23, 24 in the specification: Tango Accordion.
    TangoAccordion,
    /// Program number 24, 25 in the specification: Acoustic Guitar (nylon).
    AcousticGuitarNylon,
    /// Program number 25, 26 in the specification: Acoustic Guitar (steel).
    AcousticGuitarSteel,
    /// Program number 26, 27 in the specification: Electric Guitar (jazz).
    ElectricGuitarJazz,
    /// Program number 27, 28 in the specification: Electric Guitar (clean).
    ElectricGuitarClean,
    /// Program number 28, 29 in the specification: Electric Guitar (muted).
    ElectricGuitarMuted,
    /// Program number 29, 30 in the specification: Overdriven Guitar.
    OverdrivenGuitar,
    /// Program number 30, 31 in the specification: Distortion Guitar.
    DistortionGuitar,
    /// Program number 31, 32 in the specification: Guitar harmonics.
    GuitarHarmonics,
    /// Program number 32, 33 in the specification: Acoustic Bass.
    AcousticBass,
    /// Program number 33, 34 in the specification: Electric Bass (finger).
    ElectricBassFinger,
    /// Program number 34, 35 in the specification: Electric Bass (pick).
    ElectricBassPick,
    /// Program number 35, 36 in the specification: Fretless Bass.
    FretlessBass,
    /// Program number 36, 37 in the specification: Slap Bass 1.
    SlapBass1,
    /// Program number 37, 38 in the specification: Slap Bass 2.
    SlapBass2,
    /// Program number 38, 39 in the specification: Synth Bass 1.
    SynthBass1,
    /// Program number 39, 40 in the specification: Synth Bass 2.
    SynthBass2,
    /// Program number 40, 41 in the specification: Violin.
    Violin,
    /// Program number 41, 42 in the specification: Viola.
    Viola,
    /// Program number 42, 43 in the specification: Cello.
    Cello,
    /// Program number 43, 44 in the specification: Contrabass.
    Contrabass,
    /// Program number 44, 45 in the specification: Tremolo Strings.
    TremoloStrings,
    /// Program number 45, 46 in the specification: Pizzicato Strings.
    PizzicatoStrings,
    /// Program number 46, 47 in the specification: Orchestral Harp.
    OrchestralHarp,
    /// Program number 47, 48 in the specification: Timpani.
    Timpani,
    /// Program number 48, 49 in the specification: String Ensemble 1.
    StringEnsemble1,
    /// Program number 49, 50 in the specification: String Ensemble 2.
    StringEnsemble2,
    /// Program number 50, 51 in the specification: SynthStrings 1.
    SynthStrings1,
    /// Program number 51, 52 in the specification: SynthStrings 2.
    SynthStrings2,
    /// Program number 52, 53 in the specification: Choir Aahs.
    ChoirAahs,
    /// Program number 53, 54 in the specification: Voice Oohs.
    VoiceOohs,
    /// Program number 54, 55 in the specification: Synth Voice.
    SynthVoice,
    /// Program number 55, 56 in the specification: Orchestra Hit.
    OrchestraHit,
    /// Program number 56, 57 in the specification: Trumpet.
    Trumpet,
    /// Program number 57, 58 in the specification: Trombone.
    Trombone,
    /// Program number 58, 59 in the specification: Tuba.
    Tuba,
    /// Program number 59, 60 in the specification: Muted Trumpet.
    MutedTrumpet,
    /// Program number 60, 61 in the specification: French Horn.
    FrenchHorn,
    /// Program number 61, 62 in the specification: Brass Section.
    BrassSection,
    /// Program number 62, 63 in the specification: SynthBrass 1.
    SynthBrass1,
    /// Program number 63, 64 in the specification: SynthBrass 2.
    SynthBrass2,
    /// Program number 64, 65 in the specification: Soprano Sax.
    SopranoSax,
    /// Program number 65, 66 in the specification: Alto Sax.
    AltoSax,
    /// Program number 66, 67 in the specification: Tenor Sax.
    TenorSax,
    /// Program number 67, 68 in the specification: Baritone Sax.
    BaritoneSax,
    /// Program number 68, 69 in the specification: Oboe.
    Oboe,
    /// Program number 69, 70 in the specification: English Horn.
    EnglishHorn,
    /// Program number 70, 71 in the specification: Bassoon.
    Bassoon,
    /// Program number 71, 72 in the specification: Clarinet.
    Clarinet,
    /// Program number 72, 73 in the specification: Piccolo.
    Piccolo,
    /// Program number 73, 74 in the specification: Flute.
    Flute,
    /// Program number 74, 75 in the specification: Recorder.
    Recorder,
    /// Program number 75, 76 in the specification: Pan Flute.
    PanFlute,
    /// Program number 76, 77 in the specification: Blown Bottle.
    BlownBottle,
    /// Program number 77, 78 in the specification: Shakuhachi.
    Shakuhachi,
    /// Program number 78, 79 in the specification: Whistle.
    Whistle,
    /// Program number 79, 80 in the specification: Ocarina.
    Ocarina,
    /// Program number 80, 81 in the specification: Lead 1 (square).
    Lead1Square,
    /// Program number 81, 82 in the specification: Lead 2 (sawtooth).
    Lead2Sawtooth,
    /// Program number 82, 83 in the specification: Lead 3 (calliope).
    Lead3Calliope,
    /// Program number 83, 84 in the specification: Lead 4 (chiff).
    Lead4Chiff,
    /// Program number 84, 85 in the specification: Lead 5 (charang).
    Lead5Charang,
    /// Program number 85, 86 in the specification: Lead 6 (voice).
    Lead6Voice,
    /// Program number 86, 87 in the specification: Lead 7 (fifths).
    Lead7Fifths,
    /// Program number 87, 88 in the specification: Lead 8 (bass + lead).
    Lead8BassLead,
    /// Program number 88, 89 in the specification: Pad 1 (new age).
    Pad1NewAge,
    /// Program number 89, 90 in the specification: Pad 2 (warm).
    Pad2Warm,
    /// Program number 90, 91 in the specification: Pad 3 (polysynth).
    Pad3Polysynth,
    /// Program number 91, 92 in the specification: Pad 4 (choir).
    Pad4Choir,
    /// Program number 92, 93 in the specification: Pad 5 (bowed).
    Pad5Bowed,
    /// Program number 93, 94 in the specification: Pad 6 (metallic).
    Pad6Metallic,
    /// Program number 94, 95 in the specification: Pad 7 (halo).
    Pad7Halo,
    /// Program number 95, 96 in the specification: Pad 8 (sweep).
    Pad8Sweep,
    /// Program number 96, 97 in the specification: FX 1 (rain).
    Fx1Rain,
    /// Program number 97, 98 in the specification: FX 2 (soundtrack).
    Fx2Soundtrack,
    /// Program number 98, 99 in the specification: FX 3 (crystal).
    Fx3Crystal,
    /// Program number 99, 100 in the specification: FX 4 (atmosphere).
    Fx4Atmosphere,
    /// Program number 100, 101 in the specification: FX 5 (brightness).
    Fx5Brightness,
    /// Program number 101, 102 in the specification: FX 6 (goblins).
    Fx6Goblins,
    /// Program number 102, 103 in the specification: FX 7 (echoes).
    Fx7Echoes,
    /// Program number 103, 104 in the specification: FX 8 (sci-fi).
    Fx8SciFi,
    /// Program number 104, 105 in the specification: Sitar.
    Sitar,
    /// Program number 105, 106 in the specification: Banjo.
    Banjo,
    /// Program number 106, 107 in the specification: Shamisen.
    Shamisen,
    /// Program number 107, 108 in the specification: Koto.
    Koto,
    /// Program number 108, 109 in the specification: Kalimba.
    Kalimba,
    /// Program number 109, 110 in the specification: Bag pipe.
    BagPipe,
    /// Program number 110, 111 in the specification: Fiddle.
    Fiddle,
    /// Program number 111, 112 in the specification: Shanai.
    Shanai,
    /// Program number 112, 113 in the specification: Tinkle Bell.
    TinkleBell,
    /// Program number 113, 114 in the specification: Agogo.
    Agogo,
    /// Program number 114, 115 in the specification: Steel Drums.
    SteelDrums,
    /// Program number 115, 116 in the specification: Woodblock.
    Woodblock,
    /// Program number 116, 117 in the specification: Taiko Drum.
    TaikoDrum,
    /// Program number 117, 118 in the specification: Melodic Tom.
    MelodicTom,
    /// Program number 118, 119 in the specification: Synth Drum.
    SynthDrum,
    /// Program number 119, 120 in the specification: Reverse Cymbal.
    ReverseCymbal,
    /// Program number 120, 121 in the specification: Guitar Fret Noise.
    GuitarFretNoise,
    /// Program number 121, 122 in the specification: Breath Noise.
    BreathNoise,
    /// Program number 122, 123 in the specification: Seashore.
    Seashore,
    /// Program number 123, 124 in the specification: Bird Tweet.
    BirdTweet,
    /// Program number 124, 125 in the specification: Telephone Ring.
    TelephoneRing,
    /// Program number 125, 126 in the specification: Helicopter.
    Helicopter,
    /// Program number 126, 127 in the specification: Applause.
    Applause,
    /// Program number 127, 128 in the specification: Gunshot.
    Gunshot,
}

/// One of the 16 groups of 8 sounds, in order of program number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InstrumentGroup {
    /// Program numbers 0 to 7: Piano.
    Piano,
    /// Program numbers 8 to 15: Chromatic Percussion.
    ChromaticPercussion,
    /// Program numbers 16 to 23: Organ.
    Organ,
    /// Program numbers 24 to 31: Guitar.
    Guitar,
    /// Program numbers 32 to 39: Bass.
    Bass,
    /// Program numbers 40 to 47: Strings.
    Strings,
    /// Program numbers 48 to 55: Ensemble.
    Ensemble,
    /// Program numbers 56 to 63: Brass.
    Brass,
    /// Program numbers 64 to 71: Reed.
    Reed,
    /// Program numbers 72 to 79: Pipe.
    Pipe,
    /// Program numbers 80 to 87: Synth Lead.
    SynthLead,
    /// Program numbers 88 to 95: Synth Pad.
    SynthPad,
    /// Program numbers 96 to 103: Synth Effects.
    SynthEffects,
    /// Program numbers 104 to 111: Ethnic.
    Ethnic,
    /// Program numbers 112 to 119: Percussive.
    Percussive,
    /// Program numbers 120 to 127: Sound Effects.
    SoundEffects,
}

/// How many sounds a group has.
const GROUP_LEN: usize = 8;

const SOUNDS: [(Sound, &str); 128] = [
    (Sound::AcousticGrandPiano, "Acoustic Grand Piano"),
    (Sound::BrightAcousticPiano, "Bright Acoustic Piano"),
    (Sound::ElectricGrandPiano, "Electric Grand Piano"),
    (Sound::HonkyTonkPiano, "Honky-tonk Piano"),
    (Sound::ElectricPiano1, "Electric Piano 1"),
    (Sound::ElectricPiano2, "Electric Piano 2"),
    (Sound::Harpsichord, "Harpsichord"),
    (Sound::Clavi, "Clavi"),
    (Sound::Celesta, "Celesta"),
    (Sound::Glockenspiel, "Glockenspiel"),
    (Sound::MusicBox, "Music Box"),
    (Sound::Vibraphone, "Vibraphone"),
    (Sound::Marimba, "Marimba"),
    (Sound::Xylophone, "Xylophone"),
    (Sound::TubularBells, "Tubular Bells"),
    (Sound::Dulcimer, "Dulcimer"),
    (Sound::DrawbarOrgan, "Drawbar Organ"),
    (Sound::PercussiveOrgan, "Percussive Organ"),
    (Sound::RockOrgan, "Rock Organ"),
    (Sound::ChurchOrgan, "Church Organ"),
    (Sound::ReedOrgan, "Reed Organ"),
    (Sound::Accordion, "Accordion"),
    (Sound::Harmonica, "Harmonica"),
    (Sound::TangoAccordion, "Tango Accordion"),
    (Sound::AcousticGuitarNylon, "Acoustic Guitar (nylon)"),
    (Sound::AcousticGuitarSteel, "Acoustic Guitar (steel)"),
    (Sound::ElectricGuitarJazz, "Electric Guitar (jazz)"),
    (Sound::ElectricGuitarClean, "Electric Guitar (clean)"),
    (Sound::ElectricGuitarMuted, "Electric Guitar (muted)"),
    (Sound::OverdrivenGuitar, "Overdriven Guitar"),
    (Sound::DistortionGuitar, "Distortion Guitar"),
    (Sound::GuitarHarmonics, "Guitar harmonics"),
    (Sound::AcousticBass, "Acoustic Bass"),
    (Sound::ElectricBassFinger, "Electric Bass (finger)"),
    (Sound::ElectricBassPick, "Electric Bass (pick)"),
    (Sound::FretlessBass, "Fretless Bass"),
    (Sound::SlapBass1, "Slap Bass 1"),
    (Sound::SlapBass2, "Slap Bass 2"),
    (Sound::SynthBass1, "Synth Bass 1"),
    (Sound::SynthBass2, "Synth Bass 2"),
    (Sound::Violin, "Violin"),
    (Sound::Viola, "Viola"),
    (Sound::Cello, "Cello"),
    (Sound::Contrabass, "Contrabass"),
    (Sound::TremoloStrings, "Tremolo Strings"),
    (Sound::PizzicatoStrings, "Pizzicato Strings"),
    (Sound::OrchestralHarp, "Orchestral Harp"),
    (Sound::Timpani, "Timpani"),
    (Sound::StringEnsemble1, "String Ensemble 1"),
    (Sound::StringEnsemble2, "String Ensemble 2"),
    (Sound::SynthStrings1, "SynthStrings 1"),
    (Sound::SynthStrings2, "SynthStrings 2"),
    (Sound::ChoirAahs, "Choir Aahs"),
    (Sound::VoiceOohs, "Voice Oohs"),
    (Sound::SynthVoice, "Synth Voice"),
    (Sound::OrchestraHit, "Orchestra Hit"),
    (Sound::Trumpet, "Trumpet"),
    (Sound::Trombone, "Trombone"),
    (Sound::Tuba, "Tuba"),
    (Sound::MutedTrumpet, "Muted Trumpet"),
    (Sound::FrenchHorn, "French Horn"),
    (Sound::BrassSection, "Brass Section"),
    (Sound::SynthBrass1, "SynthBrass 1"),
    (Sound::SynthBrass2, "SynthBrass 2"),
    (Sound::SopranoSax, "Soprano Sax"),
    (Sound::AltoSax, "Alto Sax"),
    (Sound::TenorSax, "Tenor Sax"),
    (Sound::BaritoneSax, "Baritone Sax"),
    (Sound::Oboe, "Oboe"),
    (Sound::EnglishHorn, "English Horn"),
    (Sound::Bassoon, "Bassoon"),
    (Sound::Clarinet, "Clarinet"),
    (Sound::Piccolo, "Piccolo"),
    (Sound::Flute, "Flute"),
    (Sound::Recorder, "Recorder"),
    (Sound::PanFlute, "Pan Flute"),
    (Sound::BlownBottle, "Blown Bottle"),
    (Sound::Shakuhachi, "Shakuhachi"),
    (Sound::Whistle, "Whistle"),
    (Sound::Ocarina, "Ocarina"),
    (Sound::Lead1Square, "Lead 1 (square)"),
    (Sound::Lead2Sawtooth, "Lead 2 (sawtooth)"),
    (Sound::Lead3Calliope, "Lead 3 (calliope)"),
    (Sound::Lead4Chiff, "Lead 4 (chiff)"),
    (Sound::Lead5Charang, "Lead 5 (charang)"),
    (Sound::Lead6Voice, "Lead 6 (voice)"),
    (Sound::Lead7Fifths, "Lead 7 (fifths)"),
    (Sound::Lead8BassLead, "Lead 8 (bass + lead)"),
    (Sound::Pad1NewAge, "Pad 1 (new age)"),
    (Sound::Pad2Warm, "Pad 2 (warm)"),
    (Sound::Pad3Polysynth, "Pad 3 (polysynth)"),
    (Sound::Pad4Choir, "Pad 4 (choir)"),
    (Sound::Pad5Bowed, "Pad 5 (bowed)"),
    (Sound::Pad6Metallic, "Pad 6 (metallic)"),
    (Sound::Pad7Halo, "Pad 7 (halo)"),
    (Sound::Pad8Sweep, "Pad 8 (sweep)"),
    (Sound::Fx1Rain, "FX 1 (rain)"),
    (Sound::Fx2Soundtrack, "FX 2 (soundtrack)"),
    (Sound::Fx3Crystal, "FX 3 (crystal)"),
    (Sound::Fx4Atmosphere, "FX 4 (atmosphere)"),
    (Sound::Fx5Brightness, "FX 5 (brightness)"),
    (Sound::Fx6Goblins, "FX 6 (goblins)"),
    (Sound::Fx7Echoes, "FX 7 (echoes)"),
    (Sound::Fx8SciFi, "FX 8 (sci-fi)"),
    (Sound::Sitar, "Sitar"),
    (Sound::Banjo, "Banjo"),
    (Sound::Shamisen, "Shamisen"),
    (Sound::Koto, "Koto"),
    (Sound::Kalimba, "Kalimba"),
    (Sound::BagPipe, "Bag pipe"),
    (Sound::Fiddle, "Fiddle"),
    (Sound::Shanai, "Shanai"),
    (Sound::TinkleBell, "Tinkle Bell"),
    (Sound::Agogo, "Agogo"),
    (Sound::SteelDrums, "Steel Drums"),
    (Sound::Woodblock, "Woodblock"),
    (Sound::TaikoDrum, "Taiko Drum"),
    (Sound::MelodicTom, "Melodic Tom"),
    (Sound::SynthDrum, "Synth Drum"),
    (Sound::ReverseCymbal, "Reverse Cymbal"),
    (Sound::GuitarFretNoise, "Guitar Fret Noise"),
    (Sound::BreathNoise, "Breath Noise"),
    (Sound::Seashore, "Seashore"),
    (Sound::BirdTweet, "Bird Tweet"),
    (Sound::TelephoneRing, "Telephone Ring"),
    (Sound::Helicopter, "Helicopter"),
    (Sound::Applause, "Applause"),
    (Sound::Gunshot, "Gunshot"),
];

const GROUPS: [(InstrumentGroup, &str); 16] = [
    (InstrumentGroup::Piano, "Piano"),
    (InstrumentGroup::ChromaticPercussion, "Chromatic Percussion"),
    (InstrumentGroup::Organ, "Organ"),
    (InstrumentGroup::Guitar, "Guitar"),
    (InstrumentGroup::Bass, "Bass"),
    (InstrumentGroup::Strings, "Strings"),
    (InstrumentGroup::Ensemble, "Ensemble"),
    (InstrumentGroup::Brass, "Brass"),
    (InstrumentGroup::Reed, "Reed"),
    (InstrumentGroup::Pipe, "Pipe"),
    (InstrumentGroup::SynthLead, "Synth Lead"),
    (InstrumentGroup::SynthPad, "Synth Pad"),
    (InstrumentGroup::SynthEffects, "Synth Effects"),
    (InstrumentGroup::Ethnic, "Ethnic"),
    (InstrumentGroup::Percussive, "Percussive"),
    (InstrumentGroup::SoundEffects, "Sound Effects"),
];

impl Sound {
    /// Every sound, in order of program number.
    pub fn all() -> impl ExactSizeIterator<Item = Self> {
        SOUNDS.iter().map(|&(sound, _)| sound)
    }

    /// The program number that picks the sound.
    #[must_use]
    pub const fn program(self) -> U7 {
        // The discriminant is at most 127.
        U7::masked(self as u8)
    }

    /// The name of the sound (Table 2).
    #[must_use]
    pub const fn name(self) -> &'static str {
        SOUNDS[self as usize].1
    }

    /// The group the sound is in (Table 1).
    #[must_use]
    pub const fn instrument_group(self) -> InstrumentGroup {
        GROUPS[self as usize / GROUP_LEN].0
    }
}

impl From<U7> for Sound {
    /// The sound `program` picks.
    fn from(program: U7) -> Self {
        SOUNDS[usize::from(program.get())].0
    }
}

impl InstrumentGroup {
    /// Every group, in order of program number.
    pub fn all() -> impl ExactSizeIterator<Item = Self> {
        GROUPS.iter().map(|&(group, _)| group)
    }

    /// The name of the group (Table 1).
    #[must_use]
    pub const fn name(self) -> &'static str {
        GROUPS[self as usize].1
    }

    /// The 8 sounds of the group, in order of program number.
    pub fn sounds(self) -> impl Iterator<Item = Sound> {
        Sound::all().skip(self as usize * GROUP_LEN).take(GROUP_LEN)
    }
}

#[cfg(test)]
mod tests;
