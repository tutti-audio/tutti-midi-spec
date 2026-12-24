//! The Master Volume's and Master Balance's curves and the initial status of the Master Volume,
//! Fine Tuning and Coarse Tuning (General MIDI 2 sections 4.1 to 4.3). The messages are
//! [`tutti_universal_sysex::device_control`], and what a receiver keeps of them is
//! [`Master`].
//!
//! # Master Balance
//!
//! General MIDI 2 does not mention Master Balance. What is the specification's and what is
//! this crate's:
//!
//! - **The MIDI 1.0 Detailed Specification (p.57)** gives the effect, that of the balance
//!   control of a stereo amplifier, the two ends (`00 00` hard left, `7F 7F` hard right), and
//!   the two balance scalars a device keeps, the all-call one and its own. So one side gets
//!   quieter as the value leaves the centre and the other stays as it is, the centre leaves
//!   both alone, and an end silences the far side.
//! - **This crate's** is the curve of the side that gets quieter: the square law General MIDI 2
//!   gives for volume (sections 3.3.4 and 4.1), of the part of the way to that end still to go.
//!   No specification gives a curve. The two scalars multiply, as the two volumes do.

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

/// The amplitudes of the left and right sides under a Master Balance, `[left, right]`. The
/// centre, `0x2000`, leaves both at 1. Below it the right side is `(value / 8192)^2`, above it
/// the left side is `((16383 - value) / 8191)^2`, and the other side stays at 1. See the
/// [module docs](self) for what of this is the specification's.
#[must_use]
pub fn balance_gains(value: U14) -> [Amplitude; 2] {
    let value = f64::from(value.get());
    let centre = f64::from(U14::CENTER.get());
    let most = f64::from(U14::MAX.get());
    let squared = |part: f64| Amplitude::clamped(part * part);
    [
        squared(((most - value) / (most - centre)).min(1.0)),
        squared((value / centre).min(1.0)),
    ]
}

/// The amplitudes of the left and right sides of `master`'s two balances, the all-call one and
/// the device's own: side by side, the product of their [`balance_gains`].
#[must_use]
pub fn side_gains(master: &Master) -> [Amplitude; 2] {
    let [mut left, mut right] = [1.0, 1.0];
    for balance in master.balances() {
        let [l, r] = balance_gains(balance);
        left *= l.get();
        right *= r.get();
    }
    [Amplitude::clamped(left), Amplitude::clamped(right)]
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
