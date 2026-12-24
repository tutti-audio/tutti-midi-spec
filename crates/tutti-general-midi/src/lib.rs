#![doc = include_str!("../README.md")]
//!
//! # Modules
//!
//! The values here are a receiver's. A channel's values are kept by `tutti-ump`'s
//! [`ControllerState`](tutti_ump::controller_state::ControllerState), which starts with
//! [`INITIAL_VALUES`] on a General MIDI 2 receiver. The root holds what spans controllers,
//! and the rest is in modules named for what General MIDI 2 sections 2.4, 3.3, 3.4 and 4
//! name:
//!
//! - [`channel`]: Melody Channels and Rhythm Channels (section 2.4).
//! - [`channel_volume`] (CC 7, section 3.3.4), [`expression`] (CC 11, section 3.3.6) and
//!   [`pan`] (CC 10, section 3.3.5).
//! - [`portamento_time`] (CC 5, section 3.3.3).
//! - [`effect_send`] (CC 91 and 93, sections 3.3.19 and 3.3.20).
//! - [`reverb`] and [`chorus`]: the effects' types and parameters (sections 4.4 and 4.5).
//! - [`controller_destination_setting`]: what Channel Pressure and a controller reach, and the
//!   range of each (section 4.6).
//! - [`key_based_instrument_control`]: what can be set of one key of a Drum Set (section 4.8).
//! - [`pitch_bend_sensitivity`] (RPN 0, section 3.4.1) and [`modulation_depth_range`]
//!   (RPN 5, section 3.4.4, with the Modulation Depth of CC 1, section 3.3.2).
//! - [`percussion`]: which keys of a Drum Set a Note Off ends (section 2.8.1).
//! - `receiver` (feature `receiver`): a General MIDI 2 receiver of a Group's channels.
//! - `mpe` (feature `mpe`): that receiver with MPE zones.
//! - [`master`]: the Master Volume's and Master Balance's curves and the initial status of the
//!   Master Volume and Tuning (sections 4.1 to 4.3).
//! - [`slot_path`]: where Global Parameter Control finds the Reverb and the Chorus (sections
//!   4.4 and 4.5).
//! - [`system_message`]: what GM System On and Off ask of a device (section 4.9).

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

#[cfg(feature = "receiver")]
extern crate alloc;

use tutti_midi1::U14;
use tutti_ump::controller_state::InitialValues;
use tutti_units::Normalized;

pub mod channel;
pub mod channel_volume;
pub mod chorus;
pub mod controller_destination_setting;
pub mod effect_send;
pub mod expression;
pub mod key_based_instrument_control;
pub mod master;
pub mod modulation_depth_range;
#[cfg(feature = "mpe")]
#[cfg_attr(docsrs, doc(cfg(feature = "mpe")))]
pub mod mpe;
pub mod pan;
pub mod percussion;
pub mod pitch_bend_sensitivity;
pub mod portamento_time;
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub mod receiver;
pub mod reverb;
pub mod slot_path;
pub mod system_message;

/// The fewest notes a General MIDI 2 sound engine plays at once: 32 (section 2.2).
pub const POLYPHONY: usize = 32;

/// What a channel starts with on a General MIDI 2 receiver: Channel Volume 100, Pan 64,
/// Expression 127 (General MIDI 2 sections 3.3.4 to 3.3.6), a Reverb Send Level of 40 and a
/// Chorus Send Level of 0 (sections 3.3.19 and 3.3.20), a Pitch Bend Sensitivity of 2
/// semitones (section 3.4.1) and a Modulation Depth Range of 50 cents (section 3.4.4). The
/// values a [`ControllerState`](tutti_ump::controller_state::ControllerState) starts at zero,
/// off or centre are General MIDI 2's defaults for them too (sections 3.3, 3.6 and 3.7).
///
/// General MIDI System Level 1 starts with volume 100 and a bend of 2 semitones (RP-003 p.3).
pub const INITIAL_VALUES: InitialValues = InitialValues {
    volume: channel_volume::DEFAULT,
    pan: pan::DEFAULT,
    expression: expression::DEFAULT,
    reverb_send: effect_send::DEFAULT_REVERB,
    chorus_send: effect_send::DEFAULT_CHORUS,
    bend_range: pitch_bend_sensitivity::DEFAULT.range(),
    modulation_range: modulation_depth_range::DEFAULT,
};

/// The product of the positions of [`channel_volume::DEFAULT`] and [`expression::DEFAULT`],
/// read as 14-bit values with a zero LSB: the level of a channel nothing has changed.
pub const DEFAULT_LEVEL: Normalized = Normalized::clamped(
    (channel_volume::DEFAULT.get() as f64 * 128.0 / U14::MAX.get() as f64)
        * (expression::DEFAULT.get() as f64 * 128.0 / U14::MAX.get() as f64),
);

#[cfg(test)]
mod tests;
