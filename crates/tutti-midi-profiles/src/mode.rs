//! The Channel Mode messages and what a Profile's receiver does with each: [`ModeMessage`] is
//! Control Change 120 to 127 (but 122), [`ModeResponse`] is a Profile's answer to one, and
//! [`ResetAllControllers`] is what Reset All Controllers resets.
//!
//! The Drawbar Organ (M2-121 §5.1.4), the Default Drum Note Map (M2-125 §5.3) and the MPE
//! Profile (M2-120 §4.7) each state their response; the Profile's type holds it, as
//! `mode_response`.

use tutti_ump::{BendValue, ControlValue, ControllerNumber, Voice2};

/// A Channel Mode message: Control Change 120 to 127, but Local Control (122), which no Profile
/// here defines a response to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModeMessage {
    /// All Sound Off, CC#120.
    AllSoundOff,
    /// Reset All Controllers, CC#121.
    ResetAllControllers,
    /// All Notes Off, CC#123.
    AllNotesOff,
    /// Omni Mode Off, CC#124.
    OmniModeOff,
    /// Omni Mode On, CC#125.
    OmniModeOn,
    /// Mono Mode On, CC#126.
    MonoModeOn,
    /// Poly Mode On, CC#127.
    PolyModeOn,
}

impl ModeMessage {
    /// Every Mode message, in order of controller number.
    pub const ALL: [Self; 7] = [
        Self::AllSoundOff,
        Self::ResetAllControllers,
        Self::AllNotesOff,
        Self::OmniModeOff,
        Self::OmniModeOn,
        Self::MonoModeOn,
        Self::PolyModeOn,
    ];

    /// The Control Change number.
    #[must_use]
    pub const fn controller(self) -> ControllerNumber {
        match self {
            Self::AllSoundOff => ControllerNumber::ALL_SOUND_OFF,
            Self::ResetAllControllers => ControllerNumber::RESET_ALL,
            Self::AllNotesOff => ControllerNumber::ALL_NOTES_OFF,
            Self::OmniModeOff => ControllerNumber::OMNI_MODE_OFF,
            Self::OmniModeOn => ControllerNumber::OMNI_MODE_ON,
            Self::MonoModeOn => ControllerNumber::MONO_MODE_ON,
            Self::PolyModeOn => ControllerNumber::POLY_MODE_ON,
        }
    }

    /// The Mode message a Control Change number is, or `None`.
    #[must_use]
    pub fn of_controller(controller: ControllerNumber) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.controller() == controller)
    }

    /// The Mode message `voice` is, or `None` for any other message.
    #[must_use]
    pub fn of_voice(voice: Voice2) -> Option<Self> {
        match voice {
            Voice2::ControlChange { controller, .. } => Self::of_controller(controller),
            _ => None,
        }
    }
}

/// A MIDI 1.0 channel mode (the combination of Omni and Poly/Mono).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelMode {
    /// Mode 1: Omni On, Poly.
    OmniOnPoly,
    /// Mode 2: Omni On, Mono.
    OmniOnMono,
    /// Mode 3: Omni Off, Poly.
    OmniOffPoly,
    /// Mode 4: Omni Off, Mono.
    OmniOffMono,
}

impl ChannelMode {
    /// The mode's number, `1..=4`.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::OmniOnPoly => 1,
            Self::OmniOnMono => 2,
            Self::OmniOffPoly => 3,
            Self::OmniOffMono => 4,
        }
    }
}

/// What a Profile's receiver does on a Mode message it answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModeEffect {
    /// Every sounding note is released at once and muted as quickly as possible without a click
    /// or other audible noise (All Sound Off).
    MuteNotes,
    /// The Channel's controllers are reset as [`ResetAllControllers`] says.
    ResetControllers,
    /// Every sounding note is turned off, and the mode is not changed.
    TurnOffNotes,
    /// Every sounding note is turned off and the Channel is switched to the mode.
    TurnOffNotesAndSetMode(ChannelMode),
}

/// A Profile's response to one Mode message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModeResponse {
    /// The Profile states what a receiver does.
    Defined(ModeEffect),
    /// The Profile leaves the response optional and the device's own.
    DeviceSpecific,
}

/// What Reset All Controllers (CC#121) resets, as the Drawbar Organ (M2-121 §5.1.4.2) and the
/// Default Drum Note Map (M2-125 §5.3.2) state it.
///
/// When the message's value is [`DEFAULT_VALUE`](Self::DEFAULT_VALUE), a receiver resets the
/// Control Change messages to their defaults, except the [`KEPT`](Self::KEPT) ones, and Channel
/// Pressure and Pitch Bend to the values named here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResetAllControllers {}

impl ResetAllControllers {
    /// The value the message carries by default, and the only one it resets on: `0x00000000`.
    pub const DEFAULT_VALUE: ControlValue = ControlValue::MIN;

    /// What Channel Pressure is reset to: `0x00000000`.
    pub const CHANNEL_PRESSURE: ControlValue = ControlValue::MIN;

    /// What Pitch Bend is reset to: the centre, `0x80000000`.
    pub const PITCH_BEND: BendValue = BendValue::CENTER;

    /// The Control Changes that are not reset: Bank Select (0 and 32), Channel Volume (7), Pan
    /// (10) and Expression (11). Program Change is not reset either ([`keeps`](Self::keeps)).
    pub const KEPT: [ControllerNumber; 5] = [
        ControllerNumber::BANK_SELECT,
        ControllerNumber::BANK_SELECT_LSB,
        ControllerNumber::VOLUME,
        ControllerNumber::PAN,
        ControllerNumber::EXPRESSION,
    ];

    /// Whether a Reset All Controllers message with `value` resets: only `0x00000000` does.
    #[must_use]
    pub const fn applies(value: ControlValue) -> bool {
        value.get() == Self::DEFAULT_VALUE.get()
    }

    /// Whether a reset leaves the state `voice` sets as it is: a Program Change, and a Control
    /// Change of one of the [`KEPT`](Self::KEPT) numbers.
    #[must_use]
    pub fn keeps(voice: Voice2) -> bool {
        match voice {
            Voice2::ProgramChange { .. } => true,
            Voice2::ControlChange { controller, .. } => Self::KEPT.contains(&controller),
            _ => false,
        }
    }
}

/// The response the Drawbar Organ and the Default Drum Note Map share for All Sound Off, Reset
/// All Controllers and All Notes Off (M2-121 §5.1.4.1 to §5.1.4.3, M2-125 §5.3.1 to §5.3.3).
pub(crate) const fn common_response(message: ModeMessage) -> Option<ModeResponse> {
    match message {
        ModeMessage::AllSoundOff => Some(ModeResponse::Defined(ModeEffect::MuteNotes)),
        ModeMessage::ResetAllControllers => {
            Some(ModeResponse::Defined(ModeEffect::ResetControllers))
        }
        ModeMessage::AllNotesOff => Some(ModeResponse::Defined(ModeEffect::TurnOffNotes)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
