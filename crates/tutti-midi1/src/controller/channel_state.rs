//! What a Channel Voice message does to the state of its channel: the states a channel holds
//! (the program, the parameters, the controllers, the pressure and the bend), the effect a
//! message has on them, and the states Reset All Controllers returns to a normal position
//! (RP-015).

use crate::channel_mode::ResetAllControllers;
use crate::channel_voice::ChannelVoice;
use crate::controller::{ControllerNumber, Nrpn, Rpn};
use crate::{U7, U14};

/// The setting a Channel Mode message sets (MIDI 1.0 Detailed Specification, Channel Mode
/// Messages): a command whose setting a receiver keeps, not a value a chase restores. Each is
/// one setting, the last message of its pair being the one in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mode {
    /// Local Control (CC 122).
    LocalControl,
    /// Omni Mode Off or On (CC 124, 125).
    Omni,
    /// Mono Mode On or Poly Mode On (CC 126, 127).
    MonoPoly,
}

/// The value of a controller, the channel pressure or the pitch bend, as a Control Change, a
/// Channel Pressure or a Pitch Bend sets it, at MIDI 1.0 resolution.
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
    Pressure(U7),
    /// The pitch bend.
    Bend(U14),
}

/// One value of a channel's state: what a receiver that joins late has to be told to sound as
/// the channel does.
///
/// The order is the order to tell them in: the program first (a controller's meaning can
/// depend on the patch), the parameters (a bend range among them) before the bend they scale,
/// then the controllers, the pressure and the bend. The parameters go by their 14-bit number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelState {
    /// The program, set by Program Change (MIDI 2.0: with its bank).
    Program,
    /// A Registered Parameter Number (MIDI 1.0 CC 101/100, MIDI 2.0 Registered Controller).
    Registered(Rpn),
    /// A Non-Registered Parameter Number (CC 99/98, MIDI 2.0 Assignable Controller).
    Assignable(Nrpn),
    /// A controller's value.
    Controller(ControllerNumber),
    /// The channel pressure.
    Pressure,
    /// The pitch bend.
    Bend,
}

impl ChannelState {
    /// The states Reset All Controllers (CC 121) returns to a normal position (RP-015,
    /// Response to Reset All Controllers; M2-104 Appendix B.2 alike): the controllers of
    /// [`ResetAllControllers::CONTROLLERS`], the channel pressure and the pitch bend. Not the
    /// program, the bank, Volume, Pan, the effects and sound controllers, nor the parameters.
    pub const RESET_ALL_CONTROLLERS: [Self; ResetAllControllers::CONTROLLERS.len() + 2] = {
        const CONTROLLERS: [ControllerNumber; ResetAllControllers::CONTROLLERS.len()] =
            ResetAllControllers::CONTROLLERS;
        let mut all = [Self::Pressure; CONTROLLERS.len() + 2];
        let mut i = 0;
        while i < CONTROLLERS.len() {
            all[i] = Self::Controller(CONTROLLERS[i]);
            i += 1;
        }
        all[CONTROLLERS.len() + 1] = Self::Bend;
        all
    };

    /// The value that sets this state as Reset All Controllers does, or `None` for a state it
    /// keeps (exactly those not in [`RESET_ALL_CONTROLLERS`](Self::RESET_ALL_CONTROLLERS)): the
    /// controllers by [`ResetAllControllers::controller_value`], the pressure and the bend by
    /// [`ResetAllControllers::CHANNEL_PRESSURE`] and [`ResetAllControllers::PITCH_BEND`].
    #[must_use]
    pub fn reset_value(self) -> Option<StateValue> {
        match self {
            Self::Controller(controller) => ResetAllControllers::controller_value(controller)
                .map(|value| StateValue::Controller { controller, value }),
            Self::Pressure => Some(StateValue::Pressure(ResetAllControllers::CHANNEL_PRESSURE)),
            Self::Bend => Some(StateValue::Bend(ResetAllControllers::PITCH_BEND)),
            Self::Program | Self::Registered(_) | Self::Assignable(_) => None,
        }
    }
}

/// What a Channel Voice message does to its channel's state: the one classification a record
/// of what a stream said and a clip's chase share.
///
/// Notes, Polyphonic Pressure and the per-note and relative controllers are not channel state
/// ([`of`](Self::of) answers `None`): a per-note controller ends with its note (M2-104
/// section 7.4) and a relative one adds to what is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelEffect {
    /// Sets an absolute value of the channel's state.
    Sets(ChannelState),
    /// A Channel Mode message (Local Control, Omni Mode Off, Omni Mode On, Mono Mode On, Poly
    /// Mode On): a command, not a value to restore, whose setting a receiver still keeps. Omni,
    /// Mono and Poly also end the channel's notes ([`ControllerNumber::ends_notes`]).
    Mode(Mode),
    /// All Sound Off (CC 120) or All Notes Off (CC 123): ends the channel's notes and sets
    /// nothing.
    EndsNotes,
    /// Reset All Controllers (CC 121): returns what RP-015 lists to its normal position.
    ResetsControllers,
}

impl ChannelEffect {
    /// What a MIDI 1.0 Channel Voice message does, or `None` when it is no channel state. A
    /// Bank Select, a parameter select and a Data Entry are controllers here: pairing them is
    /// the caller's. `tutti_ump` reads a MIDI 2.0 message as an effect.
    #[must_use]
    pub fn of(voice: ChannelVoice) -> Option<Self> {
        match voice {
            ChannelVoice::ControlChange { controller, .. } => Self::of_controller(controller),
            ChannelVoice::ProgramChange(_) => Some(Self::Sets(ChannelState::Program)),
            ChannelVoice::ChannelPressure(_) => Some(Self::Sets(ChannelState::Pressure)),
            ChannelVoice::PitchBend(_) => Some(Self::Sets(ChannelState::Bend)),
            ChannelVoice::NoteOn { .. }
            | ChannelVoice::NoteOff { .. }
            | ChannelVoice::PolyPressure { .. } => None,
        }
    }

    /// What a Control Change of `controller` does, in either protocol, or `None` for the
    /// controllers that are events and not values: Portamento Control (CC 84), the Velocity
    /// Prefix (CC 88), Data Increment and Data Decrement (CC 96, 97).
    #[must_use]
    pub fn of_controller(controller: ControllerNumber) -> Option<Self> {
        Some(match controller {
            ControllerNumber::ALL_SOUND_OFF | ControllerNumber::ALL_NOTES_OFF => Self::EndsNotes,
            ControllerNumber::RESET_ALL => Self::ResetsControllers,
            ControllerNumber::LOCAL_CONTROL => Self::Mode(Mode::LocalControl),
            ControllerNumber::OMNI_MODE_OFF | ControllerNumber::OMNI_MODE_ON => {
                Self::Mode(Mode::Omni)
            }
            ControllerNumber::MONO_MODE_ON | ControllerNumber::POLY_MODE_ON => {
                Self::Mode(Mode::MonoPoly)
            }
            // Events, not values.
            ControllerNumber::PORTAMENTO_CONTROL
            | ControllerNumber::VELOCITY_PREFIX
            | ControllerNumber::DATA_INCREMENT
            | ControllerNumber::DATA_DECREMENT => return None,
            _ => Self::Sets(ChannelState::Controller(controller)),
        })
    }
}
