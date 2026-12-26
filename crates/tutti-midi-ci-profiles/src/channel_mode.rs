//! The "panic" style messages of a Channel, and how a Profile answers them.
//!
//! MIDI has seven *Channel Mode messages* that act on a whole Channel, such as "stop all sound".
//! They are Control Change 120 to 127, except 122 (M2-102 section 3.7). [`Message`] names them,
//! [`Response`] says what a Profile does with one, and [`ResetAllControllers`] describes how these
//! Profiles reset their knobs.
//!
//! Each of the Drawbar Organ, Default Drum Note Map and MPE Profiles states its response to each
//! message, and the Profile's type returns it from `mode_response` (M2-121 section 5.1.4, M2-125
//! section 5.3, M2-120 section 4.7).

use tutti_midi1::channel_mode::Mode;
use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::midi2;
use tutti_ump::midi2::ControlValue;

/// A Channel Mode message: Control Change 120 to 127 except 122.
///
/// Control Change 122, Local Control, has no response in any Profile here (M2-102 section 3.7,
/// M2-121 section 5.1.4).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::channel_mode::Message;
///
/// assert_eq!(Message::ALL.len(), 7);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Message {
    /// All Sound Off, Control Change 120.
    AllSoundOff,
    /// Reset All Controllers, Control Change 121.
    ResetAllControllers,
    /// All Notes Off, Control Change 123.
    AllNotesOff,
    /// Omni Mode Off, Control Change 124.
    OmniModeOff,
    /// Omni Mode On, Control Change 125.
    OmniModeOn,
    /// Mono Mode On, Control Change 126.
    MonoModeOn,
    /// Poly Mode On, Control Change 127.
    PolyModeOn,
}

impl Message {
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
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::channel_mode::Message;
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// assert_eq!(Message::AllNotesOff.controller(), ControllerNumber::ALL_NOTES_OFF);
    /// ```
    #[must_use]
    pub const fn controller(self) -> ControllerNumber {
        match self {
            Self::AllSoundOff => ControllerNumber::ALL_SOUND_OFF,
            Self::ResetAllControllers => ControllerNumber::RESET_ALL_CONTROLLERS,
            Self::AllNotesOff => ControllerNumber::ALL_NOTES_OFF,
            Self::OmniModeOff => ControllerNumber::OMNI_MODE_OFF,
            Self::OmniModeOn => ControllerNumber::OMNI_MODE_ON,
            Self::MonoModeOn => ControllerNumber::MONO_MODE_ON,
            Self::PolyModeOn => ControllerNumber::POLY_MODE_ON,
        }
    }

    /// Returns the Mode message that a Control Change number is, or `None` if it is not one
    /// of the seven.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::channel_mode::Message;
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// assert_eq!(
    ///     Message::from_controller(ControllerNumber::ALL_NOTES_OFF),
    ///     Some(Message::AllNotesOff)
    /// );
    /// assert_eq!(Message::from_controller(ControllerNumber::CHANNEL_VOLUME), None);
    /// ```
    #[must_use]
    pub fn from_controller(controller: ControllerNumber) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.controller() == controller)
    }
}

/// What a Profile's receiver does on a Channel Mode message.
///
/// The effects are those of M2-121 sections 5.1.4.1 to 5.1.4.7 and M2-125 sections 5.3.1 to 5.3.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    /// All Sound Off: every sounding note is released at once and muted as quickly as possible
    /// without a click (M2-121 §5.1.4.1).
    AllSoundOff,
    /// Reset All Controllers: the Channel's controllers are reset as [`ResetAllControllers`]
    /// says (M2-121 §5.1.4.2).
    ResetAllControllers,
    /// Every sounding note is turned off, and the mode is not changed.
    TurnOffNotes,
    /// Every sounding note is turned off and the Channel is switched to the mode.
    TurnOffNotesAndSetMode(Mode),
}

/// A Profile's answer to one Channel Mode message (M2-121 section 5.1.4, M2-125 section 5.3).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::channel_mode::{Effect, Message, Response};
/// use tutti_midi_ci_profiles::drum_note_map::Level;
///
/// assert_eq!(
///     Level::mode_response(Message::AllSoundOff),
///     Response::Effect(Effect::AllSoundOff)
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Response {
    /// The Profile states what a receiver does.
    Effect(Effect),
    /// The Profile leaves the response to the device.
    DeviceSpecific,
}

/// How the organ and drum Profiles take Reset All Controllers, Control Change 121.
///
/// They differ in two ways from the usual recommended practice, RP-015
/// ([`reset_all_controllers`](tutti_midi1::reset_all_controllers)). A receiver resets only when the
/// message has the default value, and it resets every Control Change except those the Profile names
/// (M2-121 section 5.1.4.2, M2-125 section 5.3.2). The Channel Pressure (0) and Pitch Bend (centre)
/// it resets to are [`CHANNEL_PRESSURE`](tutti_midi1::reset_all_controllers::CHANNEL_PRESSURE) and
/// [`PITCH_BEND`](tutti_midi1::reset_all_controllers::PITCH_BEND).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::channel_mode::ResetAllControllers;
///
/// assert!(ResetAllControllers::applies(ResetAllControllers::DEFAULT_VALUE));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResetAllControllers;

impl ResetAllControllers {
    /// The value the message carries by default, and the only one it resets on: `0x00000000`.
    pub const DEFAULT_VALUE: ControlValue = ControlValue::MIN;

    /// Returns `true` if a Reset All Controllers message with `value` resets the Channel: only
    /// `0x00000000` does.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::channel_mode::ResetAllControllers;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert!(ResetAllControllers::applies(ControlValue::MIN));
    /// assert!(!ResetAllControllers::applies(ControlValue::MAX));
    /// ```
    #[must_use]
    pub const fn applies(value: ControlValue) -> bool {
        value.get() == Self::DEFAULT_VALUE.get()
    }

    /// Returns `true` if Reset All Controllers leaves unchanged what `voice` sets: a Program
    /// Change, and a Control Change of Expression (CC 11) or of a controller the Profile names as
    /// kept: Bank Select (CC 0 and 32), Volume (CC 7) and Pan (CC 10).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::channel_mode::ResetAllControllers;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    ///
    /// let pan = ChannelVoice::ControlChange {
    ///     controller: ControllerNumber::PAN,
    ///     value: ControlValue::CENTER,
    /// };
    /// assert!(ResetAllControllers::keeps(pan));
    /// assert!(!ResetAllControllers::keeps(ChannelVoice::ChannelPressure(ControlValue::MAX)));
    /// ```
    #[must_use]
    pub fn keeps(voice: midi2::ChannelVoice) -> bool {
        match voice {
            midi2::ChannelVoice::ProgramChange { .. } => true,
            midi2::ChannelVoice::ControlChange { controller, .. } => [
                ControllerNumber::EXPRESSION,
                ControllerNumber::BANK_SELECT,
                ControllerNumber::BANK_SELECT_LSB,
                ControllerNumber::CHANNEL_VOLUME,
                ControllerNumber::PAN,
            ]
            .contains(&controller),
            _ => false,
        }
    }
}

/// The response the Drawbar Organ and the Default Drum Note Map share for All Sound Off, Reset All
/// Controllers and All Notes Off (M2-121 §5.1.4.1 to §5.1.4.3, M2-125 §5.3.1 to §5.3.3).
pub(crate) const fn common_response(message: Message) -> Option<Response> {
    match message {
        Message::AllSoundOff => Some(Response::Effect(Effect::AllSoundOff)),
        Message::ResetAllControllers => Some(Response::Effect(Effect::ResetAllControllers)),
        Message::AllNotesOff => Some(Response::Effect(Effect::TurnOffNotes)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
