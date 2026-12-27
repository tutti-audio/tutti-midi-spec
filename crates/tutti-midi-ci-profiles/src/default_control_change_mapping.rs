//! What each knob number should do on a general instrument.
//!
//! MIDI numbers its knobs and pedals 0 to 127, called *Control Changes*. While the Default Control
//! Change Mapping Profile is on for a Channel, each number has the function that M2-113 Appendix A
//! assigns (M2-113 sections 2.1 and 2.3).
//!
//! [`Destination::from`] is that table as data: the function, how the value is read, whether the
//! number is the high (MSB) or low (LSB) half of a 14-bit pair, and the value that Reset All
//! Controllers sets (section 2.4). This crate only describes the mapping; your program decides what
//! a knob controls. [`Level::enabled_level_on`] says whether another device has the Profile on.

use tutti_midi1::U7;
use tutti_midi1::control_change::ControllerNumber;

use crate::common::Levels;
use crate::common::standard;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_receiver::{DataController, Reset, ResetList, ResetValues, Unlisted};
use tutti_ump::midi2::ControlValue;

/// How completely a device implements the Default Control Change Mapping Profile (M2-113 §2.2,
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
/// use tutti_midi_ci_profiles::default_control_change_mapping::Level;
/// use tutti_midi_ci_profiles::common::Levels;
/// use tutti_midi1::MidiChannel;
///
/// let channel = MidiChannel::new(0).unwrap();
/// let level = Level::Partial;
/// let table = profile_table(DeviceId::Channel(channel), level.profile_id(), true);
/// assert_eq!(Level::enabled_level_on(&table, channel), Some(level));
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

    /// The Profile Id of the Profile at this level (M2-113 §2.2): Bank `0x21`,
    /// Number `0x00`, Version `0x01`. The Profile works per channel (M2-113 §2.2.1), so only a
    /// channel address counts.
    fn profile_id(self) -> id::Id {
        let level = match self {
            Self::Partial => 0x00,
            Self::MeetsMinimumRequirements => 0x01,
        };
        standard(BANK, NUMBER, U7::masked(level))
    }
}

/// The Profile Number Bank (M2-113 §2.2).
const BANK: U7 = U7::new(0x21).unwrap();
/// The Profile Number.
const NUMBER: U7 = U7::new(0x00).unwrap();

/// What a Control Change number does under the Profile (M2-113 Appendix A).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Function {
    /// Bank Select.
    BankSelect,
    /// Modulation Wheel or Lever.
    ModulationWheel,
    /// Breath Controller.
    BreathController,
    /// Foot Controller.
    FootController,
    /// Portamento Time.
    PortamentoTime,
    /// Data Entry.
    DataEntry,
    /// Channel Volume.
    ChannelVolume,
    /// Balance.
    Balance,
    /// Pan.
    Pan,
    /// Expression Controller.
    Expression,
    /// Effect Control 1.
    EffectControl1,
    /// Effect Control 2.
    EffectControl2,
    /// General Purpose Controller 1.
    GeneralPurposeController1,
    /// General Purpose Controller 2.
    GeneralPurposeController2,
    /// General Purpose Controller 3.
    GeneralPurposeController3,
    /// General Purpose Controller 4.
    GeneralPurposeController4,
    /// General Purpose Controller 5.
    GeneralPurposeController5,
    /// General Purpose Controller 6.
    GeneralPurposeController6,
    /// General Purpose Controller 7.
    GeneralPurposeController7,
    /// General Purpose Controller 8.
    GeneralPurposeController8,
    /// Damper Pedal (Sustain).
    DamperPedal,
    /// Portamento On/Off.
    PortamentoOnOff,
    /// Sostenuto.
    Sostenuto,
    /// Soft Pedal.
    SoftPedal,
    /// Legato Footswitch.
    LegatoFootswitch,
    /// Hold 2.
    Hold2,
    /// Sound Controller 1: Sound Variation.
    SoundVariation,
    /// Sound Controller 2: Timbre or Harmonic Intensity (`ControllerNumber::SOUND_CONTROLLER_2`).
    Resonance,
    /// Sound Controller 3: Release Time.
    ReleaseTime,
    /// Sound Controller 4: Attack Time.
    AttackTime,
    /// Sound Controller 5: Brightness.
    Brightness,
    /// Sound Controller 6: Decay Time.
    DecayTime,
    /// Sound Controller 7: Vibrato Rate.
    VibratoRate,
    /// Sound Controller 8: Vibrato Depth.
    VibratoDepth,
    /// Sound Controller 9: Vibrato Delay.
    VibratoDelay,
    /// Sound Controller 10: no default function.
    SoundController10,
    /// Portamento Control.
    PortamentoControl,
    /// High Resolution Velocity Prefix.
    HighResolutionVelocityPrefix,
    /// Effects 1 Depth: Reverb Send Level.
    Effects1Depth,
    /// Effects 2 Depth.
    Effects2Depth,
    /// Effects 3 Depth: Chorus Send Level.
    Effects3Depth,
    /// Effects 4 Depth.
    Effects4Depth,
    /// Effects 5 Depth.
    Effects5Depth,
    /// Data Increment.
    DataIncrement,
    /// Data Decrement.
    DataDecrement,
    /// The Non-Registered Parameter Number, whose byte the number is.
    NonRegisteredParameterNumber,
    /// The Registered Parameter Number, whose byte the number is.
    RegisteredParameterNumber,
    /// Channel Mode: All Sound Off.
    AllSoundOff,
    /// Channel Mode: Reset All Controllers.
    ResetAllControllers,
    /// Channel Mode: Local Control On/Off.
    LocalControl,
    /// Channel Mode: All Notes Off.
    AllNotesOff,
    /// Channel Mode: Omni Mode Off.
    OmniModeOff,
    /// Channel Mode: Omni Mode On.
    OmniModeOn,
    /// Channel Mode: Mono Mode On.
    MonoModeOn,
    /// Channel Mode: Poly Mode On.
    PolyModeOn,
    /// The Profile assigns no function; the device decides.
    Undefined,
}

/// How the value of a Control Change is read (M2-113 Appendix A, the Value
/// column).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Value {
    /// `0..=127`.
    Range,
    /// A switch: up to 63 is off, 64 and above is on.
    Switch,
    /// Up to 63 is normal, 64 and above is legato.
    LegatoSwitch,
    /// The value is not used: a Data Increment or Decrement is the message.
    NotApplicable,
    /// Always sent as 0.
    Zero,
    /// 0 is off, 127 is on.
    OnOff127,
    /// The number of channels, or zero when it equals the number of voices.
    ChannelCount,
    /// The Profile defines no value.
    Undefined,
}

/// The part of a 14-bit value a Control Change number carries (M2-113
/// Appendix A, the Value Used As column).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UsedAs {
    /// The most significant 7 bits.
    Msb,
    /// The least significant 7 bits.
    Lsb,
    /// The column reads "---": the number is neither half of a pair.
    Neither,
}

/// What Reset All Controllers sets the number to (M2-113 §2.4, Appendix A).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InitialValue {
    /// Reset All Controllers sets the number to this value.
    To(U7),
    /// Reset All Controllers leaves the number unchanged.
    DoNotSet,
    /// The value after the reset is chosen by the device.
    DeviceSpecific,
}

/// The destination the Default Control Change Mapping Profile assigns to one Control Change number
/// (M2-113 Appendix A, "List of Control Change Message Destinations (and Reset Values)"): what it
/// does, how its value is read, whether it is the high (MSB) or low (LSB) half of a 14-bit value,
/// and what Reset All Controllers sets it to.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::default_control_change_mapping::{Function, Destination};
/// use tutti_midi1::control_change::ControllerNumber;
///
/// let volume = Destination::from(ControllerNumber::CHANNEL_VOLUME);
/// assert_eq!(volume.function(), Function::ChannelVolume);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Destination {
    controller: ControllerNumber,
    function: Function,
    value: Value,
    part: UsedAs,
    reset: InitialValue,
}

/// The 128 rows, in order of number.
const TABLE: [Destination; 128] = table();

impl From<ControllerNumber> for Destination {
    /// Returns the assignment for `controller`.
    fn from(controller: ControllerNumber) -> Self {
        TABLE[usize::from(controller.get())]
    }
}

impl Destination {
    /// Returns every number's assignment, in order of number.
    pub fn all() -> impl Iterator<Item = Self> {
        TABLE.into_iter()
    }

    /// The Control Change number.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::default_control_change_mapping::Destination;
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// let pan = Destination::from(ControllerNumber::PAN);
    /// assert_eq!(pan.controller(), ControllerNumber::PAN);
    /// ```
    #[must_use]
    pub const fn controller(self) -> ControllerNumber {
        self.controller
    }

    /// Returns what the number does.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::default_control_change_mapping::{Destination, Function};
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// let pan = Destination::from(ControllerNumber::PAN);
    /// assert_eq!(pan.function(), Function::Pan);
    /// ```
    #[must_use]
    pub const fn function(self) -> Function {
        self.function
    }

    /// Returns how the number's value is read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::default_control_change_mapping::{Destination, Value};
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// let pan = Destination::from(ControllerNumber::PAN);
    /// assert_eq!(pan.value(), Value::Range);
    /// ```
    #[must_use]
    pub const fn value(self) -> Value {
        self.value
    }

    /// Returns the part of a 14-bit value that the number carries.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::default_control_change_mapping::{Destination, UsedAs};
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// let pan = Destination::from(ControllerNumber::PAN);
    /// assert_eq!(pan.used_as(), UsedAs::Msb);
    /// ```
    #[must_use]
    pub const fn used_as(self) -> UsedAs {
        self.part
    }

    /// Returns what Reset All Controllers sets the number to.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::default_control_change_mapping::{Destination, InitialValue};
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// let pan = Destination::from(ControllerNumber::PAN);
    /// assert_eq!(pan.initial_value(), InitialValue::DoNotSet);
    /// ```
    #[must_use]
    pub const fn initial_value(self) -> InitialValue {
        self.reset
    }
}

/// The list a receiver follows while this Profile is on, for
/// [`set_reset_lists`](tutti_midi_receiver::Receiver::set_reset_lists).
///
/// It is the Reset All Controllers column of Appendix A (section 2.4): each controller it gives
/// an initial value takes it, each it says not to set is kept, and those left to the device are
/// not named, so RP-015 decides them. Both halves of Balance (CC 8 and CC 40) are the table's 64,
/// so the pair ends a little above the middle.
///
/// # Examples
///
/// Balance goes back to the middle:
///
/// ```
/// use tutti_midi_ci_profiles::default_control_change_mapping::RESET_LIST;
/// use tutti_midi_ci_profiles::tutti_midi_receiver::Reset;
/// use tutti_midi1::control_change::ControllerNumber;
/// use tutti_ump::midi2::ControlValue;
///
/// let balance = (ControllerNumber::BALANCE, Reset::To(ControlValue::CENTER));
/// assert!(RESET_LIST.controllers.contains(&balance));
/// ```
pub const RESET_LIST: ResetList = ResetList {
    controllers: ROWS.0.split_at(ROWS.1).0,
    parameters: &[],
    settings: &[],
    unlisted: Unlisted::Rp015,
    values: ResetValues::Any,
};

const ROWS: ([(ControllerNumber, Reset); 128], usize) = reset_rows();

/// The rows of [`RESET_LIST`], and how many there are.
const fn reset_rows() -> ([(ControllerNumber, Reset); 128], usize) {
    let mut rows = [(ControllerNumber::MIN, Reset::Keep); 128];
    let (mut len, mut n) = (0, 0);
    while n < 128 {
        let row = TABLE[n];
        let reset = match row.reset {
            InitialValue::To(value) => Some(Reset::To(match value.get() {
                0 => ControlValue::MIN,
                64 => ControlValue::CENTER,
                127 => ControlValue::MAX,
                _ => panic!("an initial value of Appendix A is its least, middle or most"),
            })),
            InitialValue::DoNotSet => Some(Reset::Keep),
            InitialValue::DeviceSpecific => None,
        };
        // The numbers that are selections, commands or modes keep no value to reset.
        if let Some(reset) = reset
            && DataController::new(row.controller).is_some()
        {
            rows[len] = (row.controller, reset);
            len += 1;
        }
        n += 1;
    }
    (rows, len)
}

/// The table: numbers 0 to 63 are a fine control's MSB and LSB, whichever of
/// the two [`ControllerNumber::lsb`] says, and 64 to 127 are rows of their own.
const fn table() -> [Destination; 128] {
    let mut rows = [single_row(0); 128];
    let mut n = 0;
    while n < 128 {
        let controller = ControllerNumber::new(n).unwrap();
        let mut row = if n < 32 {
            msb_row(n)
        } else if n < 64 {
            msb_row(n - 32)
        } else {
            single_row(n)
        };
        if n < 64 {
            row.part = if controller.lsb().is_some() {
                UsedAs::Msb
            } else {
                UsedAs::Lsb
            };
        }
        row.controller = controller;
        rows[n as usize] = row;
        n += 1;
    }
    rows
}

const fn row(function: Function, value: Value, part: UsedAs, reset: InitialValue) -> Destination {
    Destination {
        controller: ControllerNumber::MIN,
        function,
        value,
        part,
        reset,
    }
}

const fn resets_to(value: u8) -> InitialValue {
    InitialValue::To(U7::new(value).unwrap())
}

/// The rows of numbers 0 to 31, each the MSB of a 14-bit pair whose LSB is
/// 32 above it.
const fn msb_row(n: u8) -> Destination {
    use Function as F;
    let (function, reset) = match n {
        0 => (F::BankSelect, InitialValue::DoNotSet),
        1 => (F::ModulationWheel, resets_to(0)),
        2 => (F::BreathController, resets_to(0)),
        4 => (F::FootController, resets_to(0)),
        5 => (F::PortamentoTime, resets_to(0)),
        6 => (F::DataEntry, InitialValue::DoNotSet),
        7 => (F::ChannelVolume, InitialValue::DoNotSet),
        8 => (F::Balance, resets_to(64)),
        10 => (F::Pan, InitialValue::DoNotSet),
        11 => (F::Expression, resets_to(127)),
        12 => (F::EffectControl1, resets_to(0)),
        13 => (F::EffectControl2, resets_to(0)),
        16 => (F::GeneralPurposeController1, InitialValue::DeviceSpecific),
        17 => (F::GeneralPurposeController2, InitialValue::DeviceSpecific),
        18 => (F::GeneralPurposeController3, InitialValue::DeviceSpecific),
        19 => (F::GeneralPurposeController4, InitialValue::DeviceSpecific),
        _ => (F::Undefined, InitialValue::DeviceSpecific),
    };
    row(function, Value::Range, UsedAs::Msb, reset)
}

/// The rows of numbers 64 to 127, each a value of its own.
const fn single_row(n: u8) -> Destination {
    use Function as F;
    use UsedAs::{Lsb, Msb, Neither};
    use Value as V;
    match n {
        64 => row(F::DamperPedal, V::Switch, Neither, resets_to(0)),
        65 => row(F::PortamentoOnOff, V::Switch, Neither, resets_to(0)),
        66 => row(F::Sostenuto, V::Switch, Neither, resets_to(0)),
        67 => row(F::SoftPedal, V::Switch, Neither, resets_to(0)),
        68 => row(F::LegatoFootswitch, V::LegatoSwitch, Neither, resets_to(0)),
        69 => row(F::Hold2, V::Switch, Neither, resets_to(0)),
        70 => row(F::SoundVariation, V::Range, Lsb, InitialValue::DoNotSet),
        71 => row(F::Resonance, V::Range, Lsb, InitialValue::DoNotSet),
        72 => row(F::ReleaseTime, V::Range, Lsb, InitialValue::DoNotSet),
        73 => row(F::AttackTime, V::Range, Lsb, InitialValue::DoNotSet),
        74 => row(F::Brightness, V::Range, Lsb, InitialValue::DoNotSet),
        75 => row(F::DecayTime, V::Range, Lsb, InitialValue::DoNotSet),
        76 => row(F::VibratoRate, V::Range, Lsb, InitialValue::DoNotSet),
        77 => row(F::VibratoDepth, V::Range, Lsb, InitialValue::DoNotSet),
        78 => row(F::VibratoDelay, V::Range, Lsb, InitialValue::DoNotSet),
        79 => row(F::SoundController10, V::Range, Lsb, InitialValue::DoNotSet),
        80 => row(
            F::GeneralPurposeController5,
            V::Range,
            Lsb,
            InitialValue::DeviceSpecific,
        ),
        81 => row(
            F::GeneralPurposeController6,
            V::Range,
            Lsb,
            InitialValue::DeviceSpecific,
        ),
        82 => row(
            F::GeneralPurposeController7,
            V::Range,
            Lsb,
            InitialValue::DeviceSpecific,
        ),
        83 => row(
            F::GeneralPurposeController8,
            V::Range,
            Lsb,
            InitialValue::DeviceSpecific,
        ),
        84 => row(F::PortamentoControl, V::Range, Lsb, InitialValue::DoNotSet),
        88 => row(
            F::HighResolutionVelocityPrefix,
            V::Range,
            Lsb,
            InitialValue::DoNotSet,
        ),
        91 => row(F::Effects1Depth, V::Range, Neither, InitialValue::DoNotSet),
        92 => row(F::Effects2Depth, V::Range, Neither, InitialValue::DoNotSet),
        93 => row(F::Effects3Depth, V::Range, Neither, InitialValue::DoNotSet),
        94 => row(F::Effects4Depth, V::Range, Neither, InitialValue::DoNotSet),
        95 => row(F::Effects5Depth, V::Range, Neither, InitialValue::DoNotSet),
        96 => row(
            F::DataIncrement,
            V::NotApplicable,
            Neither,
            InitialValue::DoNotSet,
        ),
        97 => row(
            F::DataDecrement,
            V::NotApplicable,
            Neither,
            InitialValue::DoNotSet,
        ),
        98 => row(
            F::NonRegisteredParameterNumber,
            V::Range,
            Lsb,
            resets_to(127),
        ),
        99 => row(
            F::NonRegisteredParameterNumber,
            V::Range,
            Msb,
            resets_to(127),
        ),
        100 => row(F::RegisteredParameterNumber, V::Range, Lsb, resets_to(127)),
        101 => row(F::RegisteredParameterNumber, V::Range, Msb, resets_to(127)),
        120 => row(F::AllSoundOff, V::Zero, Neither, InitialValue::DoNotSet),
        121 => row(
            F::ResetAllControllers,
            V::Zero,
            Neither,
            InitialValue::DoNotSet,
        ),
        122 => row(
            F::LocalControl,
            V::OnOff127,
            Neither,
            InitialValue::DoNotSet,
        ),
        123 => row(F::AllNotesOff, V::Zero, Neither, InitialValue::DoNotSet),
        124 => row(F::OmniModeOff, V::Zero, Neither, InitialValue::DoNotSet),
        125 => row(F::OmniModeOn, V::Zero, Neither, InitialValue::DoNotSet),
        126 => row(
            F::MonoModeOn,
            V::ChannelCount,
            Neither,
            InitialValue::DoNotSet,
        ),
        127 => row(F::PolyModeOn, V::Zero, Neither, InitialValue::DoNotSet),
        _ => row(
            F::Undefined,
            V::Undefined,
            Neither,
            InitialValue::DeviceSpecific,
        ),
    }
}

#[cfg(test)]
mod tests;
