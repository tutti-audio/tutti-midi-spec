//! What a message changes on its channel: the program, parameters, controllers, pressure and pitch
//! bend.
//!
//! Reset All Controllers returns some of them to a normal position (RP-015).

use crate::channel_voice;
use crate::control_change::{ControllerNumber, Stop};
use crate::parameter_number::{Nrpn, Rpn};
use crate::reset_all_controllers;
use crate::{U7, U14};

/// Which channel-wide setting a Channel Mode message changes (MIDI 1.0 Detailed Specification,
/// Channel Mode Messages).
///
/// It is a command a receiver keeps, not a value to restore later. In each pair, the last message
/// wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelModeSetting {
    /// Local Control (controller 122).
    LocalControl,
    /// Omni Mode Off or On (controllers 124, 125).
    Omni,
    /// Mono Mode On or Poly Mode On (controllers 126, 127).
    MonoPoly,
}

/// A value set by a controller, Channel Pressure or Pitch Bend message (MIDI 1.0 Table II).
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

/// One setting a MIDI channel keeps.
///
/// These are its program, a parameter, a controller, the pressure and the pitch bend (MIDI 1.0
/// Tables II and III). A device that joins mid-song needs each of them to sound like the rest.
///
/// The order of the variants is the order to send them in: the program first, since a controller's
/// meaning can depend on it. Then the parameters, such as the bend range, before the bend they
/// scale. Then the controllers, the pressure and the bend. Parameters sort by their 14-bit number.
///
/// # Examples
///
/// ```
/// use tutti_midi1::control_change::ChannelState;
///
/// assert!(ChannelState::Program < ChannelState::PitchBend);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelState {
    /// The program, set by Program Change (in MIDI 2.0, with its bank).
    Program,
    /// A Registered Parameter Number (controllers 101 and 100).
    Registered(Rpn),
    /// A Non-Registered Parameter Number (controllers 99 and 98).
    NonRegistered(Nrpn),
    /// A controller's value.
    Controller(ControllerNumber),
    /// The Channel Pressure.
    ChannelPressure,
    /// The Pitch Bend Change.
    PitchBend,
}

impl ChannelState {
    /// The settings Reset All Controllers returns to a normal position (RP-015; M2-104 Appendix
    /// B.2).
    ///
    /// They are the controllers of [`reset_all_controllers::SET`], the channel pressure and the
    /// pitch bend. The program, bank, Volume, Pan, effects, sound controllers and parameters are
    /// left alone.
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

    /// Returns the value Reset All Controllers gives this setting, or `None` if it leaves it alone.
    ///
    /// It is `None` exactly for the settings not in
    /// [`RESET_ALL_CONTROLLERS`](Self::RESET_ALL_CONTROLLERS).
    ///
    /// # Examples
    ///
    /// Expression goes to the top, the program stays:
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_midi1::control_change::{ChannelState, ControllerNumber, StateValue};
    ///
    /// let expression = ChannelState::Controller(ControllerNumber::EXPRESSION);
    /// assert_eq!(
    ///     expression.reset_value(),
    ///     Some(StateValue::Controller { controller: ControllerNumber::EXPRESSION, value: U7::MAX }),
    /// );
    /// assert_eq!(ChannelState::Program.reset_value(), None);
    /// ```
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

/// What a Channel Voice message does to its channel: sets a value, changes the mode, ends notes or
/// resets controllers.
///
/// Notes, polyphonic pressure and the per-note and relative controllers are not settings of a
/// channel, so [`effect`](channel_voice::Message::effect) returns `None` for them. A per-note
/// controller ends with its note (M2-104 section 7.4), and a relative one adds to what is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelEffect {
    /// Sets a value of the channel.
    Sets(ChannelState),
    /// A Channel Mode message: Local Control, Omni Off or On, Mono or Poly.
    ///
    /// It is a command whose setting a receiver keeps, not a value to restore. Omni, Mono and Poly
    /// also end the notes ([`ControllerNumber::ends_notes`]).
    Mode(ChannelModeSetting),
    /// All Sound Off ([`Stop::Cut`]) or All Notes Off ([`Stop::Release`]): ends the notes and sets
    /// nothing.
    EndsNotes(Stop),
    /// Reset All Controllers: returns what RP-015 lists to its normal position.
    ResetsControllers,
}

impl channel_voice::Message {
    /// Returns what this message does to its channel, or `None` if it changes nothing.
    ///
    /// Notes and polyphonic pressure change nothing. Bank Select, parameter selection and Data
    /// Entry come back as controllers: combining them is up to you.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, channel_voice::Message};
    /// use tutti_midi1::control_change::{ChannelEffect, ChannelState};
    ///
    /// let program = Message::ProgramChange(U7::new(5).unwrap());
    /// assert_eq!(program.effect(), Some(ChannelEffect::Sets(ChannelState::Program)));
    ///
    /// let c4 = tutti_midi1::channel_voice::NoteNumber::new(60).unwrap();
    /// assert_eq!(Message::note_on(c4, U7::MAX).effect(), None);
    /// ```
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
    /// Returns what a Control Change of this controller does, in MIDI 1.0 or 2.0.
    ///
    /// It is `None` for the controllers that are events, not values: Portamento Control (84), the
    /// Velocity Prefix (88), Data Increment and Decrement (96, 97).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::control_change::{ChannelEffect, ControllerNumber, Stop};
    ///
    /// assert_eq!(ControllerNumber::ALL_SOUND_OFF.effect(), Some(ChannelEffect::EndsNotes(Stop::Cut)));
    /// assert_eq!(ControllerNumber::DATA_INCREMENT.effect(), None);
    /// ```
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
