//! The volume and balance of the whole device, and the reset of its tuning (General MIDI 2
//! sections 4.1 to 4.3).
//!
//! "Master" means it applies to every channel together. The messages are
//! [`tutti_universal_sysex::device_control`], and what a receiver remembers of them is
//! [`Master`].
//!
//! # Master Balance
//!
//! *Balance* is the left-to-right control of a stereo amplifier: one side gets quieter and the
//! other stays as it is. General MIDI 2 does not mention it.
//!
//! The MIDI 1.0 Detailed Specification (p.57) says what it does. `00 00` is hard left and `7F 7F`
//! hard right. A device keeps two balance values, one sent to all devices and one sent to it. So
//! the centre changes neither side, and an end silences the far side.
//!
//! No specification gives the curve of the side that gets quieter. This crate uses the square law
//! that General MIDI 2 gives for volume (sections 3.3.4 and 4.1), applied to the part of the way to
//! that end that is left. The two balance values multiply, as the two volumes do.

use tutti_midi1::{U7, U14};
use tutti_units::Amplitude;
use tutti_universal_sysex::Recipient;
use tutti_universal_sysex::device_control::master::Master;

/// Returns how much to multiply the sound by at Master Volume `value`.
///
/// Loudness grows with the square of the value, as for channel volume (CC 7, section 3.3.4) and
/// Expression (CC 11), so it is
/// `(value / 16383)^2` and 0 is silence (section 4.1).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::master::volume_gain;
/// use tutti_midi1::U14;
/// use tutti_units::Amplitude;
///
/// assert_eq!(volume_gain(U14::MAX), Amplitude::UNITY);
/// assert_eq!(volume_gain(U14::MIN), Amplitude::SILENT);
/// ```
#[must_use]
pub fn volume_gain(value: U14) -> Amplitude {
    let x = f64::from(value.get()) / f64::from(U14::MAX.get());
    Amplitude::clamped(x * x)
}

/// Returns how much to multiply the sound by under both of `master`'s volumes.
///
/// One volume is sent to all devices and one to this device only. Their gains multiply (MIDI 1.0
/// Detailed Specification p.57).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::master::gain;
/// use tutti_units::Amplitude;
/// use tutti_universal_sysex::device_control::master::Master;
///
/// assert_eq!(gain(&Master::default()), Amplitude::UNITY);
/// ```
#[must_use]
pub fn gain(master: &Master) -> Amplitude {
    let volumes = master.volumes().into_iter();
    Amplitude::clamped(volumes.map(|v| volume_gain(v).get()).product())
}

/// Returns the loudness of the left and right sides under a Master Balance, as `[left, right]`.
///
/// The centre, `0x2000`, leaves both at 1. Below it the right side is `(value / 8192)^2`, above it
/// the left side is `((16383 - value) / 8191)^2`, and the other side stays at 1. The
/// [module page](self) says what of this is the specification's.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::master::balance_gains;
/// use tutti_midi1::U14;
/// use tutti_units::Amplitude;
///
/// assert_eq!(balance_gains(U14::CENTER), [Amplitude::UNITY; 2]);
/// assert_eq!(balance_gains(U14::MIN), [Amplitude::UNITY, Amplitude::SILENT]);
/// ```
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

/// Returns the loudness of the left and right sides under both of `master`'s balances.
///
/// Each side is the product of the two [`balance_gains`].
///
/// # Examples
///
/// ```
/// use tutti_general_midi::master::side_gains;
/// use tutti_units::Amplitude;
/// use tutti_universal_sysex::device_control::master::Master;
///
/// assert_eq!(side_gains(&Master::default()), [Amplitude::UNITY; 2]);
/// ```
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

/// Puts `master` back to General MIDI's starting settings for messages sent to all devices.
///
/// Master Volume returns to full (section 4.1), Master Fine and Coarse Tuning to 40H/00H
/// (sections 4.2 and 4.3), and the balance to the centre. Values sent to this device's own number
/// are the knob on the device, so they stay.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::master::{gain, reset_to_initial_status};
/// use tutti_midi1::U14;
/// use tutti_units::Amplitude;
/// use tutti_universal_sysex::Recipient;
/// use tutti_universal_sysex::device_control::master::Master;
///
/// let mut master = Master::default();
/// master.set_volume(Recipient::AllCall, U14::MIN);
/// reset_to_initial_status(&mut master);
/// assert_eq!(gain(&master), Amplitude::UNITY);
/// ```
pub fn reset_to_initial_status(master: &mut Master) {
    master.set_volume(Recipient::AllCall, U14::MAX);
    master.set_balance(Recipient::AllCall, U14::CENTER);
    master.set_fine_tuning(U14::CENTER);
    master.set_coarse_tuning(const { U7::new(0x40).unwrap() });
}

#[cfg(test)]
mod tests;
