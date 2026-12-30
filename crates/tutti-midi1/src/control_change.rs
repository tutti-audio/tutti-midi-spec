//! Control Change: the knobs, sliders and pedals, and what they change on a channel.
//!
//! See [`ControllerNumber`] for the numbers (MIDI 1.0 Table III), and [`ChannelEffect`] for what a
//! message does to a channel, including what Reset All Controllers returns. Parameter numbers,
//! registered and not, are in [`parameter_number`](crate::parameter_number).

mod channel_state;
mod number;
mod variation;

pub use channel_state::{ChannelEffect, ChannelModeSetting, ChannelState, StateValue};
pub use number::{ControllerNumber, Stop};
pub use variation::{switch_level, switch_position};

/// The pedals and switches, CC 64 to 69: the damper pedal (64), the Portamento switch (65),
/// Sostenuto (66), the soft pedal (67), the Legato Footswitch (68) and Hold 2 (69).
///
/// Where the source of a stream goes away, or an instrument is silenced apart from a message,
/// these are the ones to lift, each with a Control Change of 0.
///
/// # Examples
///
/// ```
/// use tutti_midi1::control_change::SWITCH_CONTROLLERS;
///
/// assert_eq!(SWITCH_CONTROLLERS.map(|number| number.get()), [64, 65, 66, 67, 68, 69]);
/// ```
///
/// A receiver keeps the position of each:
///
/// ```
/// # #[cfg(feature = "receiver")] {
/// # use core::num::NonZeroUsize;
/// use tutti_midi1::control_change::SWITCH_CONTROLLERS;
/// use tutti_midi1::receiver::{Config, Receiver};
/// use tutti_midi1::{MidiChannel, U7};
///
/// # let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::MIN));
/// let channel = MidiChannel::MIN;
/// for controller in SWITCH_CONTROLLERS {
///     receiver.control_change(channel, controller, U7::MAX);
/// }
/// assert!(receiver.is_damper_down(channel) && receiver.is_legato_on(channel));
/// for controller in SWITCH_CONTROLLERS {
///     receiver.control_change(channel, controller, U7::MIN);
/// }
/// assert!(!receiver.is_damper_down(channel) && !receiver.is_legato_on(channel));
/// # }
/// ```
pub const SWITCH_CONTROLLERS: [ControllerNumber; 6] = [
    ControllerNumber::DAMPER_PEDAL,
    ControllerNumber::PORTAMENTO_ON_OFF,
    ControllerNumber::SOSTENUTO,
    ControllerNumber::SOFT_PEDAL,
    ControllerNumber::LEGATO_FOOTSWITCH,
    ControllerNumber::HOLD_2,
];
