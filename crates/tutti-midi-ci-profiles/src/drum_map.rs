//! The Default Drum Note Map Profile (M2-125) as a typed table.
//!
//! While the Profile is enabled on a channel, each Note Number from 27 to 88
//! plays the drum sound M2-125 §4.1, Table 5 assigns it. [`DrumInstrument`] is
//! that table: the sound, its Mutually Exclusive Set, the recommended pan, and
//! the bit that declares it in the Profile Details Reply. [`DrumFeatures`] is the
//! reply's Inquiry Target Data (§7.1.3), the optional features and the Note
//! Numbers with a sound available. [`DrumControl`] names the controllers the
//! Profile responds to per note (§6.1) and per channel (§5). The data routes
//! nothing; an application binds it. [`DrumNoteMapLevel::enabled_on`] says
//! whether a peer has the Profile enabled on a channel.

use tutti_midi_set::{MidiSet, MidiSlot};
use tutti_midi1::U7;
use tutti_midi1::{channel_voice::ControllerNumber, channel_voice::NoteNumber};
use tutti_ump::channel_voice::ControlValue;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_ump::sysex7::first_non_seven_bit;
use tutti_units::{Pan, Unit};

use crate::data::Bitmap;
use crate::mode::{ModeMessage, ModeResponse, common_response};
use crate::profile::standard;
use crate::{DataError, ProfileLevel};
use tutti_midi_ci::{InquiryTarget, ProfileId};

/// How completely a device implements the Profile (M2-125 §3.1, Table 4, the
/// Profile Level byte).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrumNoteMapLevel {
    /// Level `0x00`: some implementation, not to the minimum requirements.
    Partial,
    /// Level `0x01`: meets the minimum requirements.
    MeetsMinimum,
}

impl ProfileLevel for DrumNoteMapLevel {
    const LEVELS: &'static [Self] = &[Self::MeetsMinimum, Self::Partial];

    /// The Profile Id of the Profile at this level (M2-125 Table 4): Bank
    /// `0x20`, Number `0x03`, Version `0x01`. The Profile works on a Channel (M2-125 §3), so
    /// only a channel address counts.
    fn profile(self) -> ProfileId {
        let level = match self {
            Self::Partial => 0x00,
            Self::MeetsMinimum => 0x01,
        };
        standard(PROFILE_BANK, PROFILE_NUMBER, U7::masked(level))
    }
}

impl DrumNoteMapLevel {
    /// What a receiver does on a Mode message (M2-125 §5.3): All Sound Off, Reset All Controllers
    /// and All Notes Off are as the Drawbar Organ's, and the response to Omni Mode Off, Omni Mode
    /// On, Mono Mode On and Poly Mode On is optional and the device's own (§5.3.4).
    #[must_use]
    pub const fn mode_response(message: ModeMessage) -> ModeResponse {
        match common_response(message) {
            Some(response) => response,
            None => ModeResponse::DeviceSpecific,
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
    pub fn members(self) -> impl Iterator<Item = DrumInstrument> {
        DrumInstrument::all().filter(move |i| i.mutually_exclusive_set() == Some(self))
    }
}

/// A drum sound of the Default Drum Note Map (M2-125 §4.1, Table 5), named
/// for the sound its Note Number plays. A sound's tone is the device's
/// own; only its role is defined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DrumInstrument {
    /// High Q.
    HighQ,
    /// Slap.
    Slap,
    /// Scratch Push.
    ScratchPush,
    /// Scratch Pull.
    ScratchPull,
    /// Sticks.
    Sticks,
    /// Square Click.
    SquareClick,
    /// Metronome Click.
    MetronomeClick,
    /// Metronome Bell.
    MetronomeBell,
    /// Acoustic Bass Drum.
    AcousticBassDrum,
    /// Bass Drum 1.
    BassDrum1,
    /// Side Stick.
    SideStick,
    /// Acoustic Snare.
    AcousticSnare,
    /// Hand Clap.
    HandClap,
    /// Electric Snare.
    ElectricSnare,
    /// Low Floor Tom.
    LowFloorTom,
    /// Closed Hi-hat.
    ClosedHiHat,
    /// High Floor Tom.
    HighFloorTom,
    /// Pedal Hi-hat.
    PedalHiHat,
    /// Low Tom.
    LowTom,
    /// Open Hi-hat.
    OpenHiHat,
    /// Low-Mid Tom.
    LowMidTom,
    /// High Mid Tom.
    HighMidTom,
    /// Crash Cymbal 1.
    CrashCymbal1,
    /// High Tom.
    HighTom,
    /// Ride Cymbal 1.
    RideCymbal1,
    /// Chinese Cymbal.
    ChineseCymbal,
    /// Ride Bell.
    RideBell,
    /// Tambourine.
    Tambourine,
    /// Splash Cymbal.
    SplashCymbal,
    /// Cowbell.
    Cowbell,
    /// Crash Cymbal 2.
    CrashCymbal2,
    /// Vibra-slap.
    VibraSlap,
    /// Ride Cymbal 2.
    RideCymbal2,
    /// High Bongo.
    HighBongo,
    /// Low Bongo.
    LowBongo,
    /// Mute High Conga.
    MuteHighConga,
    /// Open High Conga.
    OpenHighConga,
    /// Low Conga.
    LowConga,
    /// High Timbale.
    HighTimbale,
    /// Low Timbale.
    LowTimbale,
    /// High Agogo.
    HighAgogo,
    /// Low Agogo.
    LowAgogo,
    /// Cabasa.
    Cabasa,
    /// Maracas.
    Maracas,
    /// Short Whistle.
    ShortWhistle,
    /// Long Whistle.
    LongWhistle,
    /// Short Guiro.
    ShortGuiro,
    /// Long Guiro.
    LongGuiro,
    /// Claves.
    Claves,
    /// High Wood Block.
    HighWoodBlock,
    /// Low Wood Block.
    LowWoodBlock,
    /// Mute Cuica.
    MuteCuica,
    /// Open Cuica.
    OpenCuica,
    /// Mute Triangle.
    MuteTriangle,
    /// Open Triangle.
    OpenTriangle,
    /// Shaker.
    Shaker,
    /// Jingle Bell.
    JingleBell,
    /// Bell Tree.
    BellTree,
    /// Castanets.
    Castanets,
    /// Mute Surdo.
    MuteSurdo,
    /// Open Surdo.
    OpenSurdo,
    /// Applause.
    Applause,
}

/// One row of Table 5.
struct Row {
    instrument: DrumInstrument,
    name: &'static str,
    /// The Mutually Exclusive Set, 0 for none.
    set: u8,
    /// The recommended pan in percent, negative to the left.
    pan: i8,
}

const fn row(instrument: DrumInstrument, name: &'static str, set: u8, pan: i8) -> Row {
    Row {
        instrument,
        name,
        set,
        pan,
    }
}

/// Table 5, in order of Note Number from [`DrumInstrument::FIRST_NOTE`].
const TABLE: [Row; 62] = [
    row(DrumInstrument::HighQ, "High Q", 0, -23),
    row(DrumInstrument::Slap, "Slap", 0, -23),
    row(DrumInstrument::ScratchPush, "Scratch Push", 7, -16),
    row(DrumInstrument::ScratchPull, "Scratch Pull", 7, -16),
    row(DrumInstrument::Sticks, "Sticks", 0, 0),
    row(DrumInstrument::SquareClick, "Square Click", 0, -16),
    row(DrumInstrument::MetronomeClick, "Metronome Click", 0, 0),
    row(DrumInstrument::MetronomeBell, "Metronome Bell", 0, 0),
    row(DrumInstrument::AcousticBassDrum, "Acoustic Bass Drum", 0, 0),
    row(DrumInstrument::BassDrum1, "Bass Drum 1", 0, 0),
    row(DrumInstrument::SideStick, "Side Stick", 0, 0),
    row(DrumInstrument::AcousticSnare, "Acoustic Snare", 0, 0),
    row(DrumInstrument::HandClap, "Hand Clap", 0, -16),
    row(DrumInstrument::ElectricSnare, "Electric Snare", 0, 0),
    row(DrumInstrument::LowFloorTom, "Low Floor Tom", 0, -47),
    row(DrumInstrument::ClosedHiHat, "Closed Hi-hat", 1, 32),
    row(DrumInstrument::HighFloorTom, "High Floor Tom", 0, -28),
    row(DrumInstrument::PedalHiHat, "Pedal Hi-hat", 1, 32),
    row(DrumInstrument::LowTom, "Low Tom", 0, -9),
    row(DrumInstrument::OpenHiHat, "Open Hi-hat", 1, 32),
    row(DrumInstrument::LowMidTom, "Low-Mid Tom", 0, 10),
    row(DrumInstrument::HighMidTom, "High Mid Tom", 0, 29),
    row(DrumInstrument::CrashCymbal1, "Crash Cymbal 1", 0, 32),
    row(DrumInstrument::HighTom, "High Tom", 0, 48),
    row(DrumInstrument::RideCymbal1, "Ride Cymbal 1", 0, -31),
    row(DrumInstrument::ChineseCymbal, "Chinese Cymbal", 0, -31),
    row(DrumInstrument::RideBell, "Ride Bell", 0, -31),
    row(DrumInstrument::Tambourine, "Tambourine", 0, 16),
    row(DrumInstrument::SplashCymbal, "Splash Cymbal", 0, -16),
    row(DrumInstrument::Cowbell, "Cowbell", 0, 32),
    row(DrumInstrument::CrashCymbal2, "Crash Cymbal 2", 0, -31),
    row(DrumInstrument::VibraSlap, "Vibra-slap", 0, -55),
    row(DrumInstrument::RideCymbal2, "Ride Cymbal 2", 0, -31),
    row(DrumInstrument::HighBongo, "High Bongo", 0, 56),
    row(DrumInstrument::LowBongo, "Low Bongo", 0, 56),
    row(DrumInstrument::MuteHighConga, "Mute High Conga", 0, -39),
    row(DrumInstrument::OpenHighConga, "Open High Conga", 0, -39),
    row(DrumInstrument::LowConga, "Low Conga", 0, -39),
    row(DrumInstrument::HighTimbale, "High Timbale", 0, 32),
    row(DrumInstrument::LowTimbale, "Low Timbale", 0, 32),
    row(DrumInstrument::HighAgogo, "High Agogo", 0, -55),
    row(DrumInstrument::LowAgogo, "Low Agogo", 0, -55),
    row(DrumInstrument::Cabasa, "Cabasa", 0, -55),
    row(DrumInstrument::Maracas, "Maracas", 0, -63),
    row(DrumInstrument::ShortWhistle, "Short Whistle", 2, 56),
    row(DrumInstrument::LongWhistle, "Long Whistle", 2, 56),
    row(DrumInstrument::ShortGuiro, "Short Guiro", 3, 48),
    row(DrumInstrument::LongGuiro, "Long Guiro", 3, 48),
    row(DrumInstrument::Claves, "Claves", 0, 32),
    row(DrumInstrument::HighWoodBlock, "High Wood Block", 0, 56),
    row(DrumInstrument::LowWoodBlock, "Low Wood Block", 0, 56),
    row(DrumInstrument::MuteCuica, "Mute Cuica", 4, -31),
    row(DrumInstrument::OpenCuica, "Open Cuica", 4, -31),
    row(DrumInstrument::MuteTriangle, "Mute Triangle", 5, -63),
    row(DrumInstrument::OpenTriangle, "Open Triangle", 5, -63),
    row(DrumInstrument::Shaker, "Shaker", 0, 48),
    row(DrumInstrument::JingleBell, "Jingle Bell", 0, 56),
    row(DrumInstrument::BellTree, "Bell Tree", 0, 60),
    row(DrumInstrument::Castanets, "Castanets", 0, -47),
    row(DrumInstrument::MuteSurdo, "Mute Surdo", 6, -31),
    row(DrumInstrument::OpenSurdo, "Open Surdo", 6, -31),
    row(DrumInstrument::Applause, "Applause", 0, 0),
];

impl DrumInstrument {
    /// The lowest Note Number of the map (27).
    pub const FIRST_NOTE: NoteNumber = NoteNumber::new(27).unwrap();
    /// The highest Note Number of the map (88).
    pub const LAST_NOTE: NoteNumber = NoteNumber::new(88).unwrap();

    /// The instrument on `note`, or `None` for a Note Number outside 27 to 88.
    /// A device may place extra sounds on 0 through 26 and 89 through 127
    /// (M2-125 §4.1); the map does not name them.
    #[must_use]
    pub const fn of_note(note: NoteNumber) -> Option<Self> {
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

    /// The name Table 5 gives it.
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
pub enum DrumControl {
    /// Volume, CC#7 and RPNC#7; its curve is [`volume_gain`](super::volume_gain).
    Volume,
    /// Pan, RPNC#10 (and Key-Based Instrument Controller 10).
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
    /// Reverb Send Level (Effects 1 Depth), CC#91 and RPNC#91; its curve is
    /// [`send_level`](super::send_level).
    ReverbSend,
}

impl DrumControl {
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

    /// The control a Key-Based Instrument Controller's number `nn` sets, or `None` for a number
    /// outside Table 8. The Universal System Exclusive message that carries it is
    /// `tutti-universal-sysex`'s; `nn` is its Controller Number byte (M2-125 §6.2, Table 8).
    #[must_use]
    pub fn of_key_based(nn: U7) -> Option<Self> {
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
            Self::Timbre => RegisteredPerNoteController::Timbre,
            Self::ReleaseTime => RegisteredPerNoteController::ReleaseTime,
            Self::AttackTime => RegisteredPerNoteController::AttackTime,
            Self::Brightness => RegisteredPerNoteController::Brightness,
            Self::DecayTime => RegisteredPerNoteController::DecayTime,
            Self::ReverbSend => RegisteredPerNoteController::ReverbSend,
        }
    }

    /// The Control Change that sets it for the whole Channel, for the two the
    /// Profile defines per Channel (§5.1, §5.2).
    #[must_use]
    pub const fn channel_cc(self) -> Option<ControllerNumber> {
        match self {
            Self::Volume => Some(ControllerNumber::VOLUME),
            Self::ReverbSend => Some(ControllerNumber::REVERB_SEND),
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

impl MidiSlot for DrumInstrument {
    type Word = u64;

    const SLOTS: u64 = (1 << TABLE.len()) - 1;

    fn slot(self) -> u8 {
        // The discriminant is at most 61.
        self as u8
    }

    fn from_slot(slot: u8) -> Option<Self> {
        TABLE.get(usize::from(slot)).map(|row| row.instrument)
    }
}

/// What a receiver declares in its Reply to a Profile Details Inquiry for the
/// Optional Features target (M2-125 §7.1.3, Table 11): the Inquiry Target Data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DrumFeatures {
    /// Whether it responds to MIDI 2.0 Per-Note Controllers (byte 1, `D0`).
    pub per_note_controllers: bool,
    /// Whether it responds to MIDI 1.0 Key-Based Instrument Controllers (byte
    /// 1, `D1`).
    pub key_based_controllers: bool,
    /// The Note Numbers that have a default sound available (bytes 2 to 10).
    pub sounds: MidiSet<DrumInstrument>,
}

impl DrumFeatures {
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

    /// The Inquiry Target Data. The reserved bits are zero.
    #[must_use]
    pub fn to_data(self) -> [u8; Self::DATA_LEN] {
        let [features] =
            Bitmap::of_flags([self.per_note_controllers, self.key_based_controllers]).to_bytes();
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
        let sounds = Bitmap::read::<{ Self::SOUND_BYTES }>(sounds, DrumInstrument::SLOTS)?;
        Ok(Self {
            per_note_controllers: features.flag(0),
            key_based_controllers: features.flag(1),
            sounds: MidiSet::masked(sounds.bits()),
        })
    }
}

#[cfg(test)]
mod tests;
