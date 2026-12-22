//! What a Channel Voice message does to the state of its channel: the states a channel holds
//! (the program, the parameters, the controllers, the pressure and the bend), the effect a
//! message has on them, and the states Reset All Controllers returns to a normal position
//! (RP-015).

use crate::channel_voice;
use crate::control_change::{ControllerNumber, Stop};
use crate::parameter_number::{Nrpn, Rpn};
use crate::reset_all_controllers;
use crate::{U7, U14};

/// The setting a Channel Mode message sets (MIDI 1.0 Detailed Specification, Channel Mode
/// Messages): a command whose setting a receiver keeps, not a value a chase restores. Each is
/// one setting, the last message of its pair being the one in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelModeSetting {
    /// Local Control (CC 122).
    LocalControl,
    /// Omni Mode Off or On (CC 124, 125).
    Omni,
    /// Mono Mode On or Poly Mode On (CC 126, 127).
    MonoPoly,
}

/// The value of a controller, the channel pressure or the pitch bend, as a Control Change, a
/// Channel Pressure or a Pitch Bend Change sets it, at MIDI 1.0 resolution (MIDI 1.0 Detailed
/// Specification, Table II).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StateValue {
    /// A controller's value.
    Controller {
        /// The controller.
        controller: ControllerNumber,
        /// Its value.
        value: U7,
    },
    /// The channel pressure.
    ChannelPressure(U7),
    /// The pitch bend.
    PitchBend(U14),
}

/// One piece of the settings a MIDI channel holds (MIDI 1.0 Detailed Specification, Table II, Table III): its program, a parameter, a controller, the
/// pressure or the pitch bend. A device that starts listening mid-stream needs each of them to
/// sound like the others on the channel.
///
/// The order is the order to tell them in: the program first (a controller's meaning can
/// depend on the patch), the parameters (a bend range among them) before the bend they scale,
/// then the controllers, the pressure and the bend. The parameters go by their 14-bit number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelState {
    /// The program, set by Program Change (MIDI 2.0: with its bank).
    Program,
    /// A Registered Parameter Number (CC 101/100).
    Registered(Rpn),
    /// A Non-Registered Parameter Number (CC 99/98).
    NonRegistered(Nrpn),
    /// A controller's value.
    Controller(ControllerNumber),
    /// The Channel Pressure.
    ChannelPressure,
    /// The Pitch Bend Change.
    PitchBend,
}

impl ChannelState {
    /// The states Reset All Controllers (CC 121) returns to a normal position (RP-015,
    /// Response to Reset All Controllers; M2-104 Appendix B.2 alike): the controllers of
    /// [`reset_all_controllers::SET`], the channel pressure and the pitch bend. Not the
    /// program, the bank, Volume, Pan, the effects and sound controllers, nor the parameters.
    pub const RESET_ALL_CONTROLLERS: [Self; reset_all_controllers::SET.len() + 2] = {
        const CONTROLLERS: [ControllerNumber; reset_all_controllers::SET.len()] =
            reset_all_controllers::SET;
        let mut all = [Self::ChannelPressure; CONTROLLERS.len() + 2];
        let mut i = 0;
        while i < CONTROLLERS.len() {
            all[i] = Self::Controller(CONTROLLERS[i]);
            i += 1;
        }
        all[CONTROLLERS.len() + 1] = Self::PitchBend;
        all
    };

    /// The value that sets this state as Reset All Controllers does, or `None` for a state it
    /// keeps (exactly those not in [`RESET_ALL_CONTROLLERS`](Self::RESET_ALL_CONTROLLERS)): the
    /// controllers by [`reset_all_controllers::controller_value`], the pressure and the bend by
    /// [`reset_all_controllers::CHANNEL_PRESSURE`] and [`reset_all_controllers::PITCH_BEND`].
    #[must_use]
    pub fn reset_value(self) -> Option<StateValue> {
        match self {
            Self::Controller(controller) => reset_all_controllers::controller_value(controller)
                .map(|value| StateValue::Controller { controller, value }),
            Self::ChannelPressure => Some(StateValue::ChannelPressure(
                reset_all_controllers::CHANNEL_PRESSURE,
            )),
            Self::PitchBend => Some(StateValue::PitchBend(reset_all_controllers::PITCH_BEND)),
            Self::Program | Self::Registered(_) | Self::NonRegistered(_) => None,
        }
    }
}

/// What a Channel Voice message does to the settings of its channel (MIDI 1.0 Detailed
/// Specification, Table II, Table IV): changes one of them,
/// changes the mode, ends the notes, or resets the controllers.
///
/// Notes, Polyphonic Pressure and the per-note and relative controllers are not channel state
/// ([`channel_voice::Message::effect`] answers `None`): a per-note controller ends with its note (M2-104
/// section 7.4) and a relative one adds to what is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelEffect {
    /// Sets an absolute value of the channel's state.
    Sets(ChannelState),
    /// A Channel Mode message (Local Control, Omni Mode Off, Omni Mode On, Mono Mode On, Poly
    /// Mode On): a command, not a value to restore, whose setting a receiver still keeps. Omni,
    /// Mono and Poly also end the channel's notes ([`ControllerNumber::ends_notes`]).
    Mode(ChannelModeSetting),
    /// All Sound Off (CC 120, [`Stop::Cut`]) or All Notes Off (CC 123, [`Stop::Release`]):
    /// ends the channel's notes and sets nothing.
    EndsNotes(Stop),
    /// Reset All Controllers (CC 121): returns what RP-015 lists to its normal position.
    ResetsControllers,
}

impl channel_voice::Message {
    /// Returns what this message does to its channel's settings, or `None` if it changes none (a
    /// note, polyphonic pressure). Bank Select, parameter selection and Data Entry are returned
    /// as controllers: combining them into a bank or parameter is up to the caller.
    #[must_use]
    pub fn effect(&self) -> Option<ChannelEffect> {
        match *self {
            Self::ControlChange { controller, .. } => controller.effect(),
            Self::ProgramChange(_) => Some(ChannelEffect::Sets(ChannelState::Program)),
            Self::ChannelPressure(_) => Some(ChannelEffect::Sets(ChannelState::ChannelPressure)),
            Self::PitchBend(_) => Some(ChannelEffect::Sets(ChannelState::PitchBend)),
            Self::NoteOn { .. } | Self::NoteOff { .. } | Self::PolyphonicKeyPressure { .. } => None,
        }
    }
}

impl ControllerNumber {
    /// What a Control Change of this controller does, in either protocol, or `None` for the
    /// controllers that are events and not values: Portamento Control (CC 84), the Velocity
    /// Prefix (CC 88), Data Increment and Data Decrement (CC 96, 97).
    #[must_use]
    pub fn effect(self) -> Option<ChannelEffect> {
        Some(match self {
            Self::ALL_SOUND_OFF => ChannelEffect::EndsNotes(Stop::Cut),
            Self::ALL_NOTES_OFF => ChannelEffect::EndsNotes(Stop::Release),
            Self::RESET_ALL_CONTROLLERS => ChannelEffect::ResetsControllers,
            Self::LOCAL_CONTROL => ChannelEffect::Mode(ChannelModeSetting::LocalControl),
            Self::OMNI_MODE_OFF | Self::OMNI_MODE_ON => {
                ChannelEffect::Mode(ChannelModeSetting::Omni)
            }
            Self::MONO_MODE_ON | Self::POLY_MODE_ON => {
                ChannelEffect::Mode(ChannelModeSetting::MonoPoly)
            }
            // Events, not values.
            Self::PORTAMENTO_CONTROL
            | Self::HIGH_RESOLUTION_VELOCITY_PREFIX
            | Self::DATA_INCREMENT
            | Self::DATA_DECREMENT => return None,
            _ => ChannelEffect::Sets(ChannelState::Controller(self)),
        })
    }
}
