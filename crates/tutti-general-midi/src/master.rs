//! The Master Volume's curve and the initial status of the Master Volume, Fine Tuning and
//! Coarse Tuning (General MIDI 2 sections 4.1 to 4.3). The messages are
//! [`tutti_universal_sysex::device_control`], and what a receiver keeps of them is
//! [`Master`].
//!
//! Master Balance has no curve here: General MIDI 2 does not mention it, and the MIDI 1.0
//! Detailed Specification (p.57) says it has the effect of a stereo amplifier's balance control
//! and gives none. The curve is the instrument's.

use tutti_midi1::{U7, U14};
use tutti_units::Amplitude;
use tutti_universal_sysex::Recipient;
use tutti_universal_sysex::device_control::master::Master;

/// The amplitude of a Master Volume: the volume is proportional to the square of the value, as
/// for CC 7 and CC 11 (section 3.3.4), so `(value / 16383)^2`, and `0` is off (section 4.1).
#[must_use]
pub fn volume_gain(value: U14) -> Amplitude {
    let x = f64::from(value.get()) / f64::from(U14::MAX.get());
    Amplitude::clamped(x * x)
}

/// The gain of `master`'s two volumes, the all-call one and the device's own: the product of
/// their [`volume_gain`]s (MIDI 1.0 Detailed Specification p.57).
#[must_use]
pub fn gain(master: &Master) -> Amplitude {
    let volumes = master.volumes().into_iter();
    Amplitude::clamped(volumes.map(|v| volume_gain(v).get()).product())
}

/// Returns `master` to General MIDI's initial status: what the All Call messages set goes back
/// to its default (Master Volume 7FH/7FH, section 4.1; Master Fine and Coarse Tuning 40H/00H,
/// sections 4.2 and 4.3; the balance centred). The scalars received on the device's own ID are
/// the device's knob and stay.
pub fn reset_to_initial_status(master: &mut Master) {
    master.set_volume(Recipient::AllCall, U14::MAX);
    master.set_balance(Recipient::AllCall, U14::CENTER);
    master.set_fine_tuning(U14::CENTER);
    master.set_coarse_tuning(const { U7::new(0x40).unwrap() });
}

#[cfg(test)]
mod tests;
