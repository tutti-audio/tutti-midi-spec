//! The drum sounds and the key of each.

use tutti_midi_set::Slot;
use tutti_midi1::channel_voice::NoteNumber;

/// A drum sound, named for what its key plays on a Rhythm Channel.
///
/// General MIDI System Level 1 names the keys 35 to 81 (RP-003, Table 3), General MIDI 2's
/// Standard Set the keys 27 to 87 (Appendix B), and the Default Drum Note Map Profile the keys 27
/// to 88 (M2-125 section 4.1, Table 5). They are the same sounds on the same keys, so one type
/// names them all; [`name`](Self::name) is written as Table 5 of M2-125 writes it.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::percussion::Sound;
/// use tutti_midi1::channel_voice::NoteNumber;
///
/// let snare = Sound::from_note_number(NoteNumber::new(38).unwrap());
/// assert_eq!(snare, Some(Sound::AcousticSnare));
/// assert_eq!(Sound::AcousticSnare.name(), "Acoustic Snare");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sound {
    /// The High Q sound, on Note Number 27.
    HighQ,
    /// The Slap sound, on Note Number 28.
    Slap,
    /// The Scratch Push sound, on Note Number 29.
    ScratchPush,
    /// The Scratch Pull sound, on Note Number 30.
    ScratchPull,
    /// The Sticks sound, on Note Number 31.
    Sticks,
    /// The Square Click sound, on Note Number 32.
    SquareClick,
    /// The Metronome Click sound, on Note Number 33.
    MetronomeClick,
    /// The Metronome Bell sound, on Note Number 34.
    MetronomeBell,
    /// The Acoustic Bass Drum sound, on Note Number 35.
    AcousticBassDrum,
    /// The Bass Drum 1 sound, on Note Number 36.
    BassDrum1,
    /// The Side Stick sound, on Note Number 37.
    SideStick,
    /// The Acoustic Snare sound, on Note Number 38.
    AcousticSnare,
    /// The Hand Clap sound, on Note Number 39.
    HandClap,
    /// The Electric Snare sound, on Note Number 40.
    ElectricSnare,
    /// The Low Floor Tom sound, on Note Number 41.
    LowFloorTom,
    /// The Closed Hi-hat sound, on Note Number 42.
    ClosedHiHat,
    /// The High Floor Tom sound, on Note Number 43.
    HighFloorTom,
    /// The Pedal Hi-hat sound, on Note Number 44.
    PedalHiHat,
    /// The Low Tom sound, on Note Number 45.
    LowTom,
    /// The Open Hi-hat sound, on Note Number 46.
    OpenHiHat,
    /// The Low-Mid Tom sound, on Note Number 47.
    LowMidTom,
    /// The High Mid Tom sound, on Note Number 48.
    HighMidTom,
    /// The Crash Cymbal 1 sound, on Note Number 49.
    CrashCymbal1,
    /// The High Tom sound, on Note Number 50.
    HighTom,
    /// The Ride Cymbal 1 sound, on Note Number 51.
    RideCymbal1,
    /// The Chinese Cymbal sound, on Note Number 52.
    ChineseCymbal,
    /// The Ride Bell sound, on Note Number 53.
    RideBell,
    /// The Tambourine sound, on Note Number 54.
    Tambourine,
    /// The Splash Cymbal sound, on Note Number 55.
    SplashCymbal,
    /// The Cowbell sound, on Note Number 56.
    Cowbell,
    /// The Crash Cymbal 2 sound, on Note Number 57.
    CrashCymbal2,
    /// The Vibra-slap sound, on Note Number 58.
    VibraSlap,
    /// The Ride Cymbal 2 sound, on Note Number 59.
    RideCymbal2,
    /// The High Bongo sound, on Note Number 60.
    HighBongo,
    /// The Low Bongo sound, on Note Number 61.
    LowBongo,
    /// The Mute High Conga sound, on Note Number 62.
    MuteHighConga,
    /// The Open High Conga sound, on Note Number 63.
    OpenHighConga,
    /// The Low Conga sound, on Note Number 64.
    LowConga,
    /// The High Timbale sound, on Note Number 65.
    HighTimbale,
    /// The Low Timbale sound, on Note Number 66.
    LowTimbale,
    /// The High Agogo sound, on Note Number 67.
    HighAgogo,
    /// The Low Agogo sound, on Note Number 68.
    LowAgogo,
    /// The Cabasa sound, on Note Number 69.
    Cabasa,
    /// The Maracas sound, on Note Number 70.
    Maracas,
    /// The Short Whistle sound, on Note Number 71.
    ShortWhistle,
    /// The Long Whistle sound, on Note Number 72.
    LongWhistle,
    /// The Short Guiro sound, on Note Number 73.
    ShortGuiro,
    /// The Long Guiro sound, on Note Number 74.
    LongGuiro,
    /// The Claves sound, on Note Number 75.
    Claves,
    /// The High Wood Block sound, on Note Number 76.
    HighWoodBlock,
    /// The Low Wood Block sound, on Note Number 77.
    LowWoodBlock,
    /// The Mute Cuica sound, on Note Number 78.
    MuteCuica,
    /// The Open Cuica sound, on Note Number 79.
    OpenCuica,
    /// The Mute Triangle sound, on Note Number 80.
    MuteTriangle,
    /// The Open Triangle sound, on Note Number 81.
    OpenTriangle,
    /// The Shaker sound, on Note Number 82.
    Shaker,
    /// The Jingle Bell sound, on Note Number 83.
    JingleBell,
    /// The Bell Tree sound, on Note Number 84.
    BellTree,
    /// The Castanets sound, on Note Number 85.
    Castanets,
    /// The Mute Surdo sound, on Note Number 86.
    MuteSurdo,
    /// The Open Surdo sound, on Note Number 87.
    OpenSurdo,
    /// The Applause sound, on Note Number 88.
    Applause,
}

/// Each sound and its name, in order of key from [`Sound::FIRST_NOTE`].
const TABLE: [(Sound, &str); 62] = [
    (Sound::HighQ, "High Q"),
    (Sound::Slap, "Slap"),
    (Sound::ScratchPush, "Scratch Push"),
    (Sound::ScratchPull, "Scratch Pull"),
    (Sound::Sticks, "Sticks"),
    (Sound::SquareClick, "Square Click"),
    (Sound::MetronomeClick, "Metronome Click"),
    (Sound::MetronomeBell, "Metronome Bell"),
    (Sound::AcousticBassDrum, "Acoustic Bass Drum"),
    (Sound::BassDrum1, "Bass Drum 1"),
    (Sound::SideStick, "Side Stick"),
    (Sound::AcousticSnare, "Acoustic Snare"),
    (Sound::HandClap, "Hand Clap"),
    (Sound::ElectricSnare, "Electric Snare"),
    (Sound::LowFloorTom, "Low Floor Tom"),
    (Sound::ClosedHiHat, "Closed Hi-hat"),
    (Sound::HighFloorTom, "High Floor Tom"),
    (Sound::PedalHiHat, "Pedal Hi-hat"),
    (Sound::LowTom, "Low Tom"),
    (Sound::OpenHiHat, "Open Hi-hat"),
    (Sound::LowMidTom, "Low-Mid Tom"),
    (Sound::HighMidTom, "High Mid Tom"),
    (Sound::CrashCymbal1, "Crash Cymbal 1"),
    (Sound::HighTom, "High Tom"),
    (Sound::RideCymbal1, "Ride Cymbal 1"),
    (Sound::ChineseCymbal, "Chinese Cymbal"),
    (Sound::RideBell, "Ride Bell"),
    (Sound::Tambourine, "Tambourine"),
    (Sound::SplashCymbal, "Splash Cymbal"),
    (Sound::Cowbell, "Cowbell"),
    (Sound::CrashCymbal2, "Crash Cymbal 2"),
    (Sound::VibraSlap, "Vibra-slap"),
    (Sound::RideCymbal2, "Ride Cymbal 2"),
    (Sound::HighBongo, "High Bongo"),
    (Sound::LowBongo, "Low Bongo"),
    (Sound::MuteHighConga, "Mute High Conga"),
    (Sound::OpenHighConga, "Open High Conga"),
    (Sound::LowConga, "Low Conga"),
    (Sound::HighTimbale, "High Timbale"),
    (Sound::LowTimbale, "Low Timbale"),
    (Sound::HighAgogo, "High Agogo"),
    (Sound::LowAgogo, "Low Agogo"),
    (Sound::Cabasa, "Cabasa"),
    (Sound::Maracas, "Maracas"),
    (Sound::ShortWhistle, "Short Whistle"),
    (Sound::LongWhistle, "Long Whistle"),
    (Sound::ShortGuiro, "Short Guiro"),
    (Sound::LongGuiro, "Long Guiro"),
    (Sound::Claves, "Claves"),
    (Sound::HighWoodBlock, "High Wood Block"),
    (Sound::LowWoodBlock, "Low Wood Block"),
    (Sound::MuteCuica, "Mute Cuica"),
    (Sound::OpenCuica, "Open Cuica"),
    (Sound::MuteTriangle, "Mute Triangle"),
    (Sound::OpenTriangle, "Open Triangle"),
    (Sound::Shaker, "Shaker"),
    (Sound::JingleBell, "Jingle Bell"),
    (Sound::BellTree, "Bell Tree"),
    (Sound::Castanets, "Castanets"),
    (Sound::MuteSurdo, "Mute Surdo"),
    (Sound::OpenSurdo, "Open Surdo"),
    (Sound::Applause, "Applause"),
];

impl Sound {
    /// The lowest key with a sound (27).
    pub const FIRST_NOTE: NoteNumber = NoteNumber::new(27).unwrap();
    /// The highest key with a sound (88).
    pub const LAST_NOTE: NoteNumber = NoteNumber::new(88).unwrap();

    /// Returns the sound on `note`, or `None` for a key outside 27 to 88.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::percussion::Sound;
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// assert_eq!(Sound::from_note_number(NoteNumber::new(10).unwrap()), None);
    /// ```
    #[must_use]
    pub const fn from_note_number(note: NoteNumber) -> Option<Self> {
        let n = note.get();
        if n >= Self::FIRST_NOTE.get() && n <= Self::LAST_NOTE.get() {
            Some(TABLE[(n - Self::FIRST_NOTE.get()) as usize].0)
        } else {
            None
        }
    }

    /// Every sound, in order of key.
    pub fn all() -> impl Iterator<Item = Self> {
        TABLE.iter().map(|&(sound, _)| sound)
    }

    /// The key the sound plays on.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::percussion::Sound;
    ///
    /// assert_eq!(Sound::AcousticSnare.note_number().get(), 38);
    /// ```
    #[must_use]
    pub const fn note_number(self) -> NoteNumber {
        // The discriminant is at most 61, so the key is at most 88 and `masked` leaves it.
        NoteNumber::masked(Self::FIRST_NOTE.get() + self as u8)
    }

    /// The name of the sound.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::percussion::Sound;
    ///
    /// assert_eq!(Sound::Shaker.name(), "Shaker");
    /// ```
    #[must_use]
    pub const fn name(self) -> &'static str {
        TABLE[self as usize].1
    }
}

/// A sound's place in a set of sounds is its key, counted from [`Sound::FIRST_NOTE`].
impl Slot for Sound {
    type Bits = u64;

    const SLOTS: u64 = (1 << TABLE.len()) - 1;

    fn position(self) -> u8 {
        // The discriminant is at most 61.
        self as u8
    }

    fn from_position(slot: u8) -> Option<Self> {
        TABLE.get(usize::from(slot)).map(|&(sound, _)| sound)
    }
}
