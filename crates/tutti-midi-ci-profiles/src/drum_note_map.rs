//! The Default Drum Note Map Profile (M2-125) as a typed table.
//!
//! While the Profile is enabled on a channel, each Note Number from 27 to 88
//! plays the drum sound M2-125 §4.1, Table 5 assigns it. [`Instrument`] is
//! that table: the sound, its Mutually Exclusive Set, the recommended pan, and
//! the bit that declares it in the Profile Details Reply. [`Features`] is the
//! reply's Inquiry Target Data (§7.1.3), the optional features and the Note
//! Numbers with a sound available. [`Control`] names the controllers the
//! Profile responds to per note (§6.1) and per channel (§5). This crate only describes the
//! controls; it does not change a sound. Your program binds them to its own parameters.
//! [`Level::enabled_level_on`] says
//! whether a peer has the Profile enabled on a channel.

use tutti_midi_set::{Set, Slot};
use tutti_midi1::U7;
use tutti_midi1::{channel_voice::NoteNumber, control_change::ControllerNumber};
use tutti_ump::midi2::ControlValue;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_ump::sysex7::first_non_seven_bit;
use tutti_units::{Amplitude, Db, Pan, Unit};

use crate::channel_mode::{self, common_response};
use crate::common::Levels;
use crate::common::standard;
use crate::data::Bitmap;
use crate::profile_details::DataError;
use tutti_midi_ci::profile_configuration::details::InquiryTarget;
use tutti_midi_ci::profile_configuration::id;

/// Returns the gain that a volume controller value sets: 0 dB at the maximum value and
/// silence (`-inf` dB) at 0.
///
/// The curve is `40 * log10(value / 0xFFFFFFFF)` dB, so the amplitude goes as the square of
/// the value. It applies to Control Change 7 and Registered Per-Note Controller 7 in the
/// Default Drum Note Map (M2-125 §5.1 and §6.1.1, Table 6 and Table 7). The Drawbar Organ
/// has the same curve (M2-121 §5.1.3, Table 8 and Table 9) in
/// [`drawbar_organ::volume_gain`](crate::drawbar_organ::volume_gain).
///
/// # Notes
///
/// Each row of those tables lists a seven-bit value and the 32-bit value M2-115
/// scales it to; its dB column is the seven-bit figure, `40 * log10(n / 127)`
/// for `n` of 96, 64, 32 and 16 (`-4.86`, `-11.90`, `-23.95`, `-35.99`). The
/// 32-bit values (`0xC1041041`, `0x80000000`, `0x40000000`, `0x20000000`) give
/// `-4.91`, `-12.04`, `-24.08` and `-36.12` here, because M2-115's scaling is
/// not linear.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::drum_note_map::volume_gain;
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::Db;
///
/// assert_eq!(volume_gain(ControlValue::MAX), Db::new(0.0));
/// ```
#[must_use]
pub fn volume_gain(value: ControlValue) -> Db {
    crate::curve::volume_gain(value)
}

/// Returns the Reverb Send Level that a value sets, from 0 to 1 (100%) at the maximum value.
/// It is linear in amplitude (Control Change 91 in M2-125 §5.2, Registered Per-Note
/// Controller 91 in §6.1.8).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::drum_note_map::reverb_send_level;
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::Amplitude;
///
/// assert_eq!(reverb_send_level(ControlValue::MAX), Amplitude::new(1.0).unwrap());
/// ```
#[must_use]
pub fn reverb_send_level(value: ControlValue) -> Amplitude {
    Amplitude::clamped(value.normalized().get())
}

/// How completely a device implements the Default Drum Note Map Profile (M2-125 §3.1, Table 4,
/// the Profile Level byte).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
/// # use tutti_midi_ci::header::Header;
/// # use tutti_midi_ci::profile_configuration::initiator::Initiator;
/// # use tutti_midi_ci::profile_configuration::initiator::Table;
/// # use tutti_midi_ci::message::Decoded;
/// # use tutti_midi_ci::Muid;
/// # use tutti_midi_ci::profile_configuration::id::Id;
/// # use tutti_midi_ci::message::Message;
/// # use tutti_midi_ci::profile_configuration::NumberOfChannels;
/// # use tutti_midi_ci::profile_configuration::EnabledReport;
/// # use tutti_midi_ci::profile_configuration::Message as ConfigurationMessage;
/// # use tutti_ump::Instant;
/// # // The table an Initiator keeps after the peer reports `profile` enabled at `address`.
/// # fn profile_table(address: tutti_midi_ci::header::DeviceId, profile: Id, _enabled: bool) -> Table {
/// #     let (own, peer) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
/// #     let now = Instant::from_micros(0);
/// #     let mut initiator = Initiator::new(own, peer, std::time::Duration::from_secs(1), now, &mut Vec::new());
/// #     let mut header = Header::new(peer);
/// #     header.device_id = address;
/// #     let report = EnabledReport { header, profile, channels: Some(NumberOfChannels::new(1).unwrap()) };
/// #     let message = Message::ProfileConfiguration(ConfigurationMessage::EnabledReport(report));
/// #     initiator.on_message(&Decoded::Message(message), now, &mut Vec::new());
/// #     initiator.table().clone()
/// # }
/// use tutti_midi_ci_profiles::common::Levels;
/// use tutti_midi_ci_profiles::drum_note_map::Level;
/// use tutti_midi1::MidiChannel;
///
/// let channel = MidiChannel::new(9).unwrap();
/// let table = profile_table(DeviceId::Channel(channel), Level::MeetsMinimumRequirements.profile_id(), true);
/// assert_eq!(Level::enabled_level_on(&table, channel), Some(Level::MeetsMinimumRequirements));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// Level `0x00`: some implementation, not to the minimum requirements.
    Partial,
    /// Level `0x01`: meets the minimum requirements.
    MeetsMinimumRequirements,
}

impl Levels for Level {
    const LEVELS: &'static [Self] = &[Self::MeetsMinimumRequirements, Self::Partial];
    const HIGHEST_POSSIBLE: Option<Self> = Some(Self::MeetsMinimumRequirements);

    /// The Profile Id of the Profile at this level (M2-125 Table 4): Bank
    /// `0x20`, Number `0x03`, Version `0x01`. The Profile works on a Channel (M2-125 §3), so
    /// only a channel address counts.
    fn profile_id(self) -> id::Id {
        let level = match self {
            Self::Partial => 0x00,
            Self::MeetsMinimumRequirements => 0x01,
        };
        standard(PROFILE_BANK, PROFILE_NUMBER, U7::masked(level))
    }
}

impl Level {
    /// Returns what a receiver does on a Mode message (M2-125 §5.3). The responses to All Sound
    /// Off, Reset All Controllers and All Notes Off are the same as the Drawbar Organ's; the
    /// device chooses its response to Omni Mode Off, Omni Mode On, Mono Mode On and Poly Mode On
    /// (§5.3.4).
    #[must_use]
    pub const fn mode_response(message: channel_mode::Message) -> channel_mode::Response {
        match common_response(message) {
            Some(response) => response,
            None => channel_mode::Response::DeviceSpecific,
        }
    }
}

/// The Profile Number Bank (M2-125 Table 4).
const PROFILE_BANK: U7 = U7::new(0x20).unwrap();
/// The Profile Number.
const PROFILE_NUMBER: U7 = U7::new(0x03).unwrap();

/// A Mutually Exclusive Set (M2-125 §4.1), numbered `1..=7` as Table 5
/// numbers them: when any sound of a set starts, the other sounds of the
/// same set are muted.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Unit)]
#[unit(range(
    what = "a Mutually Exclusive Set (1 to 7)",
    valid = |raw| raw >= 1 && raw <= 7
))]
pub struct MutuallyExclusiveSet(u8);

impl MutuallyExclusiveSet {
    /// The sounds of the set, in order of Note Number.
    pub fn members(self) -> impl Iterator<Item = Instrument> {
        Instrument::all().filter(move |i| i.mutually_exclusive_set() == Some(self))
    }
}

/// A drum sound of the Default Drum Note Map (M2-125 §4.1, Table 5), named
/// for the sound its Note Number plays; the names are the General MIDI percussion names. A
/// sound's tone is the device's own; only its role is defined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Instrument {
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

/// One row of Table 5.
struct Row {
    instrument: Instrument,
    name: &'static str,
    /// The Mutually Exclusive Set, 0 for none.
    set: u8,
    /// The recommended pan in percent, negative to the left.
    pan: i8,
}

const fn row(instrument: Instrument, name: &'static str, set: u8, pan: i8) -> Row {
    Row {
        instrument,
        name,
        set,
        pan,
    }
}

/// Table 5, in order of Note Number from [`Instrument::FIRST_NOTE`].
const TABLE: [Row; 62] = [
    row(Instrument::HighQ, "High Q", 0, -23),
    row(Instrument::Slap, "Slap", 0, -23),
    row(Instrument::ScratchPush, "Scratch Push", 7, -16),
    row(Instrument::ScratchPull, "Scratch Pull", 7, -16),
    row(Instrument::Sticks, "Sticks", 0, 0),
    row(Instrument::SquareClick, "Square Click", 0, -16),
    row(Instrument::MetronomeClick, "Metronome Click", 0, 0),
    row(Instrument::MetronomeBell, "Metronome Bell", 0, 0),
    row(Instrument::AcousticBassDrum, "Acoustic Bass Drum", 0, 0),
    row(Instrument::BassDrum1, "Bass Drum 1", 0, 0),
    row(Instrument::SideStick, "Side Stick", 0, 0),
    row(Instrument::AcousticSnare, "Acoustic Snare", 0, 0),
    row(Instrument::HandClap, "Hand Clap", 0, -16),
    row(Instrument::ElectricSnare, "Electric Snare", 0, 0),
    row(Instrument::LowFloorTom, "Low Floor Tom", 0, -47),
    row(Instrument::ClosedHiHat, "Closed Hi-hat", 1, 32),
    row(Instrument::HighFloorTom, "High Floor Tom", 0, -28),
    row(Instrument::PedalHiHat, "Pedal Hi-hat", 1, 32),
    row(Instrument::LowTom, "Low Tom", 0, -9),
    row(Instrument::OpenHiHat, "Open Hi-hat", 1, 32),
    row(Instrument::LowMidTom, "Low-Mid Tom", 0, 10),
    row(Instrument::HighMidTom, "High Mid Tom", 0, 29),
    row(Instrument::CrashCymbal1, "Crash Cymbal 1", 0, 32),
    row(Instrument::HighTom, "High Tom", 0, 48),
    row(Instrument::RideCymbal1, "Ride Cymbal 1", 0, -31),
    row(Instrument::ChineseCymbal, "Chinese Cymbal", 0, -31),
    row(Instrument::RideBell, "Ride Bell", 0, -31),
    row(Instrument::Tambourine, "Tambourine", 0, 16),
    row(Instrument::SplashCymbal, "Splash Cymbal", 0, -16),
    row(Instrument::Cowbell, "Cowbell", 0, 32),
    row(Instrument::CrashCymbal2, "Crash Cymbal 2", 0, -31),
    row(Instrument::VibraSlap, "Vibra-slap", 0, -55),
    row(Instrument::RideCymbal2, "Ride Cymbal 2", 0, -31),
    row(Instrument::HighBongo, "High Bongo", 0, 56),
    row(Instrument::LowBongo, "Low Bongo", 0, 56),
    row(Instrument::MuteHighConga, "Mute High Conga", 0, -39),
    row(Instrument::OpenHighConga, "Open High Conga", 0, -39),
    row(Instrument::LowConga, "Low Conga", 0, -39),
    row(Instrument::HighTimbale, "High Timbale", 0, 32),
    row(Instrument::LowTimbale, "Low Timbale", 0, 32),
    row(Instrument::HighAgogo, "High Agogo", 0, -55),
    row(Instrument::LowAgogo, "Low Agogo", 0, -55),
    row(Instrument::Cabasa, "Cabasa", 0, -55),
    row(Instrument::Maracas, "Maracas", 0, -63),
    row(Instrument::ShortWhistle, "Short Whistle", 2, 56),
    row(Instrument::LongWhistle, "Long Whistle", 2, 56),
    row(Instrument::ShortGuiro, "Short Guiro", 3, 48),
    row(Instrument::LongGuiro, "Long Guiro", 3, 48),
    row(Instrument::Claves, "Claves", 0, 32),
    row(Instrument::HighWoodBlock, "High Wood Block", 0, 56),
    row(Instrument::LowWoodBlock, "Low Wood Block", 0, 56),
    row(Instrument::MuteCuica, "Mute Cuica", 4, -31),
    row(Instrument::OpenCuica, "Open Cuica", 4, -31),
    row(Instrument::MuteTriangle, "Mute Triangle", 5, -63),
    row(Instrument::OpenTriangle, "Open Triangle", 5, -63),
    row(Instrument::Shaker, "Shaker", 0, 48),
    row(Instrument::JingleBell, "Jingle Bell", 0, 56),
    row(Instrument::BellTree, "Bell Tree", 0, 60),
    row(Instrument::Castanets, "Castanets", 0, -47),
    row(Instrument::MuteSurdo, "Mute Surdo", 6, -31),
    row(Instrument::OpenSurdo, "Open Surdo", 6, -31),
    row(Instrument::Applause, "Applause", 0, 0),
];

impl Instrument {
    /// The lowest Note Number of the map (27).
    pub const FIRST_NOTE: NoteNumber = NoteNumber::new(27).unwrap();
    /// The highest Note Number of the map (88).
    pub const LAST_NOTE: NoteNumber = NoteNumber::new(88).unwrap();

    /// Returns the instrument on `note`, or `None` for a Note Number outside 27 to 88.
    /// A device may place extra sounds on 0 through 26 and 89 through 127
    /// (M2-125 §4.1); the map does not name them.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drum_note_map::Instrument;
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let snare = Instrument::from_note_number(NoteNumber::new(38).unwrap());
    /// assert_eq!(snare, Some(Instrument::AcousticSnare));
    /// assert_eq!(Instrument::from_note_number(NoteNumber::new(10).unwrap()), None);
    /// ```
    #[must_use]
    pub const fn from_note_number(note: NoteNumber) -> Option<Self> {
        let n = note.get();
        if n >= Self::FIRST_NOTE.get() && n <= Self::LAST_NOTE.get() {
            Some(TABLE[(n - Self::FIRST_NOTE.get()) as usize].instrument)
        } else {
            None
        }
    }

    /// Every instrument, in order of Note Number.
    pub fn all() -> impl Iterator<Item = Self> {
        TABLE.iter().map(|row| row.instrument)
    }

    const fn index(self) -> usize {
        self as usize
    }

    /// The Note Number the instrument plays on.
    #[must_use]
    pub const fn note(self) -> NoteNumber {
        // The discriminant is at most 61, so the note is at most 88 and
        // `masked` leaves it unchanged.
        NoteNumber::masked(Self::FIRST_NOTE.get() + self as u8)
    }

    /// Returns the name the specification gives the sound (Table 5).
    #[must_use]
    pub const fn name(self) -> &'static str {
        TABLE[self.index()].name
    }

    /// The Mutually Exclusive Set it belongs to, if any.
    #[must_use]
    pub const fn mutually_exclusive_set(self) -> Option<MutuallyExclusiveSet> {
        MutuallyExclusiveSet::new(TABLE[self.index()].set)
    }

    /// The recommended (optional) pan position (M2-125 §4.1, Table 5).
    #[must_use]
    pub fn recommended_pan(self) -> Pan {
        Pan::clamped(f64::from(TABLE[self.index()].pan) / 100.0)
    }
}

/// A control the Profile responds to on a Note Number or a Channel (M2-125 §5
/// and §6.1, Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Control {
    /// Volume: Control Change 7 and Registered Per-Note Controller 7. Its curve is [`volume_gain`].
    Volume,
    /// Pan: Registered Per-Note Controller 10 (and Key-Based Instrument Controller 10).
    Pan,
    /// Timbre/Harmonic Intensity, controller 71.
    Timbre,
    /// Release Time, controller 72.
    ReleaseTime,
    /// Attack Time, controller 73.
    AttackTime,
    /// Brightness, controller 74.
    Brightness,
    /// Decay Time, controller 75.
    DecayTime,
    /// Reverb Send Level (Effects 1 Depth): Control Change 91 and Registered Per-Note
    /// Controller 91. Its curve is
    /// [`reverb_send_level`].
    ReverbSend,
}

impl Control {
    /// Every control, in order of controller number.
    pub const ALL: [Self; 8] = [
        Self::Volume,
        Self::Pan,
        Self::Timbre,
        Self::ReleaseTime,
        Self::AttackTime,
        Self::Brightness,
        Self::DecayTime,
        Self::ReverbSend,
    ];

    /// The controller number: the Registered Per-Note Controller's index
    /// (§6.1), the Key-Based Instrument Controller's `nn` (§6.2, Table 8) and,
    /// for Volume and Reverb Send, the Control Change's (§5.1, §5.2).
    #[must_use]
    pub const fn number(self) -> U7 {
        // The Registered Per-Note Controller's index is the number (§6.1).
        U7::masked(self.per_note().number())
    }

    /// Returns the control that a Key-Based Instrument Controller's number `nn` sets, or `None`
    /// for a number outside Table 8. `nn` is the Controller Number byte of the Universal System
    /// Exclusive message that carries it, which this crate does not read (M2-125 §6.2).
    #[must_use]
    pub fn from_controller_number(nn: U7) -> Option<Self> {
        Self::ALL.into_iter().find(|control| control.number() == nn)
    }

    /// The 32-bit value a Key-Based Instrument Controller's 7-bit value `vv` stands for: the
    /// value of the Registered Per-Note Controller of the same control, scaled up as M2-115 scales
    /// a 7-bit value (M2-125 §6.2, Table 8).
    #[must_use]
    pub fn key_based_value(vv: U7) -> ControlValue {
        ControlValue::from(vv)
    }

    /// The Registered Per-Note Controller that sets it on one Note Number.
    #[must_use]
    pub const fn per_note(self) -> RegisteredPerNoteController {
        match self {
            Self::Volume => RegisteredPerNoteController::Volume,
            Self::Pan => RegisteredPerNoteController::Pan,
            Self::Timbre => RegisteredPerNoteController::SoundController2,
            Self::ReleaseTime => RegisteredPerNoteController::SoundController3,
            Self::AttackTime => RegisteredPerNoteController::SoundController4,
            Self::Brightness => RegisteredPerNoteController::SoundController5,
            Self::DecayTime => RegisteredPerNoteController::SoundController6,
            Self::ReverbSend => RegisteredPerNoteController::Effects1Depth,
        }
    }

    /// The Control Change that sets it for the whole Channel, for the two the
    /// Profile defines per Channel (§5.1, §5.2).
    #[must_use]
    pub const fn channel_cc(self) -> Option<ControllerNumber> {
        match self {
            Self::Volume => Some(ControllerNumber::CHANNEL_VOLUME),
            Self::ReverbSend => Some(ControllerNumber::EFFECTS_1_DEPTH),
            _ => None,
        }
    }

    /// The default 32-bit value, for the controls with one (§5.1, §6.1.1,
    /// §6.1.3 to §6.1.7): Volume `0xC8000000`, the relative sound controls
    /// `0x80000000` (no change). Pan and Reverb Send state none.
    #[must_use]
    pub const fn default_value(self) -> Option<ControlValue> {
        match self {
            Self::Volume => Some(ControlValue::new(0xC800_0000)),
            Self::Timbre
            | Self::ReleaseTime
            | Self::AttackTime
            | Self::Brightness
            | Self::DecayTime => Some(ControlValue::CENTER),
            Self::Pan | Self::ReverbSend => None,
        }
    }
}

impl Slot for Instrument {
    type Bits = u64;

    const SLOTS: u64 = (1 << TABLE.len()) - 1;

    fn position(self) -> u8 {
        // The discriminant is at most 61.
        self as u8
    }

    fn from_position(slot: u8) -> Option<Self> {
        TABLE.get(usize::from(slot)).map(|row| row.instrument)
    }
}

/// What a receiver of the Default Drum Note Map Profile declares in its Reply to a Profile
/// Details Inquiry for the Optional Features target (M2-125 §7.1.3, Table 11): the Inquiry Target Data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Features {
    /// Whether the receiver responds to MIDI 2.0 Per-Note Controllers (byte 1, bit `D0`).
    pub per_note_controllers: bool,
    /// Whether the receiver responds to MIDI 1.0 Key-Based Instrument Controllers (byte 1,
    /// bit `D1`).
    pub key_based_controllers: bool,
    /// The Note Numbers that have a default sound available (bytes 2 to 10).
    pub sounds: Set<Instrument>,
}

impl Features {
    /// The Inquiry Target of the Optional Features Details message (§7.1.1).
    pub const INQUIRY_TARGET: InquiryTarget = InquiryTarget::new(U7::new(0x01).unwrap());

    /// The length of the Inquiry Target Data in bytes: the features byte and
    /// nine bytes of sounds (Table 11).
    pub const DATA_LEN: usize = 10;

    /// The data bytes of the sounds: nine bytes of seven bits, bit `n` the sound of the `n`th Note
    /// Number from 27 (Table 11).
    const SOUND_BYTES: usize = Self::DATA_LEN - 1;

    /// `D0` and `D1` of byte 1; the others are reserved.
    const FEATURE_BITS: u64 = 0b11;

    /// Returns the Inquiry Target Data. The reserved bits are zero.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drum_note_map::Features;
    ///
    /// let features = Features { per_note_controllers: true, ..Features::default() };
    /// let data = features.to_data();
    /// assert_eq!(data[0], 0b01);
    /// assert_eq!(Features::from_data(&data), Ok(features));
    /// ```
    #[must_use]
    pub fn to_data(self) -> [u8; Self::DATA_LEN] {
        let [features] =
            Bitmap::from([self.per_note_controllers, self.key_based_controllers]).to_bytes();
        let sounds = Bitmap::new(self.sounds.bits()).to_bytes::<{ Self::SOUND_BYTES }>();
        let mut data = [features; Self::DATA_LEN];
        // Byte 1 is the features; the sounds fill the rest.
        data[1..].copy_from_slice(&sounds);
        data
    }

    /// Reads the Inquiry Target Data.
    ///
    /// # Errors
    ///
    /// [`DataError`] for anything but ten bytes with the reserved bits clear: a reserved bit is
    /// refused, not ignored.
    pub fn from_data(data: &[u8]) -> Result<Self, DataError> {
        let (features, sounds) = data
            .split_first()
            .filter(|_| data.len() == Self::DATA_LEN)
            .ok_or(DataError::Length {
                expected: Self::DATA_LEN,
                got: data.len(),
            })?;
        if let Some(index) = first_non_seven_bit(data) {
            return Err(DataError::NotSevenBit { index });
        }
        let features = Bitmap::read::<1>(&[*features], Self::FEATURE_BITS)?;
        let sounds = Bitmap::read::<{ Self::SOUND_BYTES }>(sounds, Instrument::SLOTS)?;
        Ok(Self {
            per_note_controllers: features.flag(0),
            key_based_controllers: features.flag(1),
            sounds: Set::masked(sounds.bits()),
        })
    }
}

#[cfg(test)]
mod tests;
