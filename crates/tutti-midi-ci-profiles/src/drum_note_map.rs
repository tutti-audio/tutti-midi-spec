//! The Default Drum Note Map Profile: which drum sound each note plays.
//!
//! While this Profile is on for a Channel, each *Note Number* (the key pressed) from 27 to 88 plays
//! the drum sound that M2-125 section 4.1, Table 5 assigns it. The sounds, their keys and names
//! are General MIDI's [`Sound`]; [`MutuallyExclusiveSet`] and [`recommended_pan_position`] are
//! what the table says of each besides.
//!
//! [`Controller`] names the controllers the Profile answers per note (section 6.1) and per Channel
//! (section 5). [`Features`] is a device's answer about its optional features and the notes that
//! have a sound (section 7.1.3). This crate only describes the controls; your program connects them
//! to its own sound. [`Level::enabled_level_on`] says whether another device has the Profile on.

use tutti_general_midi::percussion::Sound;
use tutti_midi_set::{Set, Slot};
use tutti_midi1::U7;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::data_format::first_non_seven_bit;
use tutti_ump::midi2::ControlValue;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_units::{Amplitude, Db, Normalized, Pan, RoundFrom, Unit};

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

/// Returns the volume controller value that sets `gain`: the reverse of [`volume_gain`].
///
/// Returns `None` for a gain above 0 dB, which the Profile has no value for, and for NaN. Use it
/// to send a note its volume as Registered Per-Note Controller 7, which the receiver adds, in dB,
/// to the volume of the Channel (M2-125 §6.1.1).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::drum_note_map::{volume_gain, volume_value};
/// use tutti_ump::midi2::ControlValue;
/// use tutti_units::Db;
///
/// assert_eq!(volume_value(Db::new(0.0)), Some(ControlValue::MAX));
/// let half = ControlValue::new(0x8000_0000);
/// assert_eq!(volume_value(volume_gain(half)), Some(half));
/// assert_eq!(volume_value(Db::new(1.0)), None);
/// ```
#[must_use]
pub fn volume_value(gain: Db) -> Option<ControlValue> {
    crate::curve::volume_value(gain)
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
    Amplitude::clamped(Normalized::round_from(value).get())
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
    /// Level `0x00`: implemented in part, short of the minimum.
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
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::channel_mode::{Message, Response};
    /// use tutti_midi_ci_profiles::drum_note_map::Level;
    ///
    /// assert_eq!(Level::mode_response(Message::OmniModeOn), Response::DeviceSpecific);
    /// ```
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

/// A group of drum sounds where starting one silences the others.
///
/// An open and a closed hi-hat are the familiar case. M2-125 section 4.1 calls it a *Mutually
/// Exclusive Set* and numbers them 1 to 7, as Table 5 does.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::percussion::Sound;
/// use tutti_midi_ci_profiles::drum_note_map::MutuallyExclusiveSet;
/// use tutti_midi_ci_profiles::tutti_general_midi;
///
/// let set = MutuallyExclusiveSet::from_sound(Sound::OpenCuica).unwrap();
/// assert_eq!(Some(set), MutuallyExclusiveSet::new(4));
/// ```
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Unit)]
#[unit(range(
    what = "a Mutually Exclusive Set (1 to 7)",
    valid = |raw| raw >= 1 && raw <= 7
))]
pub struct MutuallyExclusiveSet(u8);

impl MutuallyExclusiveSet {
    /// Returns the set `sound` belongs to (M2-125 section 4.1, Table 5), or `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::percussion::Sound;
    /// use tutti_midi_ci_profiles::drum_note_map::MutuallyExclusiveSet;
    /// use tutti_midi_ci_profiles::tutti_general_midi;
    ///
    /// let set = MutuallyExclusiveSet::from_sound(Sound::OpenCuica);
    /// assert_eq!(set, MutuallyExclusiveSet::new(4));
    /// assert_eq!(MutuallyExclusiveSet::from_sound(Sound::Shaker), None);
    /// ```
    #[must_use]
    pub const fn from_sound(sound: Sound) -> Option<Self> {
        Self::new(TABLE[sound as usize].0)
    }

    /// The sounds of the set, in order of Note Number.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::percussion::Sound;
    /// use tutti_midi_ci_profiles::drum_note_map::MutuallyExclusiveSet;
    /// use tutti_midi_ci_profiles::tutti_general_midi;
    ///
    /// let set = MutuallyExclusiveSet::new(4).unwrap();
    /// assert!(set.members().any(|sound| sound == Sound::OpenCuica));
    /// ```
    pub fn members(self) -> impl Iterator<Item = Sound> {
        Sound::all().filter(move |&sound| Self::from_sound(sound) == Some(self))
    }
}

/// What Table 5 says of each [`Sound`] besides its name, in order of key: the Mutually Exclusive
/// Set, 0 for none, and the recommended pan in percent, negative to the left.
#[rustfmt::skip]
const TABLE: [(u8, i8); 62] = [
    (0, -23), // High Q
    (0, -23), // Slap
    (7, -16), // Scratch Push
    (7, -16), // Scratch Pull
    (0, 0), // Sticks
    (0, -16), // Square Click
    (0, 0), // Metronome Click
    (0, 0), // Metronome Bell
    (0, 0), // Acoustic Bass Drum
    (0, 0), // Bass Drum 1
    (0, 0), // Side Stick
    (0, 0), // Acoustic Snare
    (0, -16), // Hand Clap
    (0, 0), // Electric Snare
    (0, -47), // Low Floor Tom
    (1, 32), // Closed Hi-hat
    (0, -28), // High Floor Tom
    (1, 32), // Pedal Hi-hat
    (0, -9), // Low Tom
    (1, 32), // Open Hi-hat
    (0, 10), // Low-Mid Tom
    (0, 29), // High Mid Tom
    (0, 32), // Crash Cymbal 1
    (0, 48), // High Tom
    (0, -31), // Ride Cymbal 1
    (0, -31), // Chinese Cymbal
    (0, -31), // Ride Bell
    (0, 16), // Tambourine
    (0, -16), // Splash Cymbal
    (0, 32), // Cowbell
    (0, -31), // Crash Cymbal 2
    (0, -55), // Vibra-slap
    (0, -31), // Ride Cymbal 2
    (0, 56), // High Bongo
    (0, 56), // Low Bongo
    (0, -39), // Mute High Conga
    (0, -39), // Open High Conga
    (0, -39), // Low Conga
    (0, 32), // High Timbale
    (0, 32), // Low Timbale
    (0, -55), // High Agogo
    (0, -55), // Low Agogo
    (0, -55), // Cabasa
    (0, -63), // Maracas
    (2, 56), // Short Whistle
    (2, 56), // Long Whistle
    (3, 48), // Short Guiro
    (3, 48), // Long Guiro
    (0, 32), // Claves
    (0, 56), // High Wood Block
    (0, 56), // Low Wood Block
    (4, -31), // Mute Cuica
    (4, -31), // Open Cuica
    (5, -63), // Mute Triangle
    (5, -63), // Open Triangle
    (0, 48), // Shaker
    (0, 56), // Jingle Bell
    (0, 60), // Bell Tree
    (0, -47), // Castanets
    (6, -31), // Mute Surdo
    (6, -31), // Open Surdo
    (0, 0), // Applause
];

/// The recommended (optional) pan position of `sound` (M2-125 section 4.1, Table 5).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::percussion::Sound;
/// use tutti_midi_ci_profiles::drum_note_map::recommended_pan_position;
/// use tutti_midi_ci_profiles::tutti_general_midi;
/// use tutti_units::Pan;
///
/// assert_eq!(recommended_pan_position(Sound::Applause), Pan::clamped(0.0));
/// ```
#[must_use]
pub fn recommended_pan_position(sound: Sound) -> Pan {
    Pan::clamped(f64::from(TABLE[sound as usize].1) / 100.0)
}

/// A control the Profile responds to on a Note Number or a Channel (M2-125 §5
/// and §6.1, Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Controller {
    /// Volume: Control Change 7 and Registered Per-Note Controller 7. Its curve is [`volume_gain`].
    Volume,
    /// Pan: Registered Per-Note Controller 10 (and Key-Based Instrument Controller 10).
    Pan,
    /// Timbre/Harmonic Intensity, controller 71.
    TimbreHarmonicIntensity,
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
    ReverbSendLevel,
}

impl Controller {
    /// Every control, in order of controller number.
    pub const ALL: [Self; 8] = [
        Self::Volume,
        Self::Pan,
        Self::TimbreHarmonicIntensity,
        Self::ReleaseTime,
        Self::AttackTime,
        Self::Brightness,
        Self::DecayTime,
        Self::ReverbSendLevel,
    ];

    /// The controller number: the Registered Per-Note Controller's index
    /// (§6.1), the Key-Based Instrument Controller's `nn` (§6.2, Table 8) and,
    /// for Volume and Reverb Send, the Control Change's (§5.1, §5.2).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drum_note_map::Controller;
    ///
    /// assert_eq!(Controller::Pan.number().get(), 10);
    /// ```
    #[must_use]
    pub const fn number(self) -> U7 {
        // The Registered Per-Note Controller's index is the number (§6.1).
        U7::masked(self.per_note().number())
    }

    /// Returns the control that a Key-Based Instrument Controller's number `nn` sets, or `None`
    /// for a number outside Table 8. `nn` is the Controller Number byte of the Universal System
    /// Exclusive message that carries it, which this crate does not read (M2-125 §6.2).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drum_note_map::Controller;
    /// use tutti_midi1::U7;
    ///
    /// let nn = U7::new(74).unwrap();
    /// assert_eq!(Controller::from_controller_number(nn), Some(Controller::Brightness));
    /// ```
    #[must_use]
    pub fn from_controller_number(nn: U7) -> Option<Self> {
        Self::ALL.into_iter().find(|control| control.number() == nn)
    }

    /// The 32-bit value a Key-Based Instrument Controller's 7-bit value `vv` stands for: the
    /// value of the Registered Per-Note Controller of the same control, scaled up as M2-115 scales
    /// a 7-bit value (M2-125 §6.2, Table 8).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drum_note_map::Controller;
    /// use tutti_midi1::U7;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert_eq!(Controller::key_based_value(U7::MIN), ControlValue::MIN);
    /// ```
    #[must_use]
    pub fn key_based_value(vv: U7) -> ControlValue {
        ControlValue::from(vv)
    }

    /// The Registered Per-Note Controller that sets it on one Note Number.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drum_note_map::Controller;
    /// use tutti_ump::midi2::RegisteredPerNoteController;
    ///
    /// assert_eq!(Controller::Volume.per_note(), RegisteredPerNoteController::Volume);
    /// ```
    #[must_use]
    pub const fn per_note(self) -> RegisteredPerNoteController {
        match self {
            Self::Volume => RegisteredPerNoteController::Volume,
            Self::Pan => RegisteredPerNoteController::Pan,
            Self::TimbreHarmonicIntensity => RegisteredPerNoteController::SoundController2,
            Self::ReleaseTime => RegisteredPerNoteController::SoundController3,
            Self::AttackTime => RegisteredPerNoteController::SoundController4,
            Self::Brightness => RegisteredPerNoteController::SoundController5,
            Self::DecayTime => RegisteredPerNoteController::SoundController6,
            Self::ReverbSendLevel => RegisteredPerNoteController::Effects1Depth,
        }
    }

    /// The Control Change that sets it for the whole Channel, for the two the
    /// Profile defines per Channel (§5.1, §5.2).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drum_note_map::Controller;
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// assert_eq!(Controller::Volume.control_change(), Some(ControllerNumber::CHANNEL_VOLUME));
    /// assert_eq!(Controller::Pan.control_change(), None);
    /// ```
    #[must_use]
    pub const fn control_change(self) -> Option<ControllerNumber> {
        match self {
            Self::Volume => Some(ControllerNumber::CHANNEL_VOLUME),
            Self::ReverbSendLevel => Some(ControllerNumber::EFFECTS_1_DEPTH),
            _ => None,
        }
    }

    /// The default 32-bit value, for the controls with one (§5.1, §6.1.1,
    /// §6.1.3 to §6.1.7): Volume `0xC8000000`, the relative sound controls
    /// `0x80000000` (no change). Pan and Reverb Send state none.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::drum_note_map::Controller;
    ///
    /// assert_eq!(Controller::Pan.default_value(), None);
    /// ```
    #[must_use]
    pub const fn default_value(self) -> Option<ControlValue> {
        match self {
            Self::Volume => Some(ControlValue::new(0xC800_0000)),
            Self::TimbreHarmonicIntensity
            | Self::ReleaseTime
            | Self::AttackTime
            | Self::Brightness
            | Self::DecayTime => Some(ControlValue::CENTER),
            Self::Pan | Self::ReverbSendLevel => None,
        }
    }
}

/// Which optional features and which sounds a drum device has.
///
/// It is the data a device sends when asked about the Optional Features target (M2-125 section
/// 7.1.3, Table 11).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::drum_note_map::Features;
///
/// let features = Features { per_note_controllers: true, ..Features::default() };
/// assert_eq!(Features::from_data(&features.to_data()), Ok(features));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Features {
    /// Whether the receiver responds to MIDI 2.0 Per-Note Controllers (byte 1, bit `D0`).
    pub per_note_controllers: bool,
    /// Whether the receiver responds to MIDI 1.0 Key-Based Instrument Controllers (byte 1,
    /// bit `D1`).
    pub key_based_controllers: bool,
    /// The Note Numbers that have a default sound available (bytes 2 to 10).
    pub sounds: Set<Sound>,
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
    ///
    /// # Examples
    ///
    /// See the example on [`to_data`](Self::to_data).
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
        let sounds = Bitmap::read::<{ Self::SOUND_BYTES }>(sounds, Sound::SLOTS)?;
        Ok(Self {
            per_note_controllers: features.is_set(0),
            key_based_controllers: features.is_set(1),
            sounds: Set::masked(sounds.bits()),
        })
    }
}

#[cfg(test)]
mod tests;
