//! The gain curves that a controller value sets under the Drawbar Organ and Default Drum
//! Note Map Profiles.

use tutti_ump::channel_voice::ControlValue;
use tutti_units::{Amplitude, Db};

/// Returns the gain that a volume controller value sets: 0 dB at the maximum value and
/// silence (`-inf` dB) at 0.
///
/// The curve is `40 * log10(value / 0xFFFFFFFF)` dB, so the amplitude goes as the square of
/// the value. It applies to Control Change 7 and Registered Per-Note Controller 7 in the
/// Default Drum Note Map (M2-125 §5.1 and §6.1.1, Table 6 and Table 7) and to Control Change 7
/// and 11 in the Drawbar Organ (M2-121 §5.1.3, Table 8 and Table 9).
///
/// # Notes
///
/// Each row of those tables lists a seven-bit value and the 32-bit value M2-115
/// scales it to; its dB column is the seven-bit figure, `40 * log10(n / 127)`
/// for `n` of 96, 64, 32 and 16 (`-4.86`, `-11.90`, `-23.95`, `-35.99`). The
/// 32-bit values (`0xC1041041`, `0x80000000`, `0x40000000`, `0x20000000`) give
/// `-4.91`, `-12.04`, `-24.08` and `-36.12` here, because M2-115's scaling is
/// not linear.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::volume_gain;
/// use tutti_ump::channel_voice::ControlValue;
/// use tutti_units::Db;
///
/// assert_eq!(volume_gain(ControlValue::MAX), Db::new(0.0));
/// ```
#[must_use]
pub fn volume_gain(value: ControlValue) -> Db {
    // `log10(0)` is `-inf`, which `Db` carries as silence.
    Db::new(40.0 * value.normalized().get().log10())
}

/// Returns the reverb send level that a value sets, from 0 to 1 (100%) at the maximum value.
/// It is linear in amplitude (Control Change 91 in M2-125 §5.2, Registered Per-Note
/// Controller 91 in §6.1.8).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::send_level;
/// use tutti_ump::channel_voice::ControlValue;
/// use tutti_units::Amplitude;
///
/// assert_eq!(send_level(ControlValue::MAX), Amplitude::new(1.0).unwrap());
/// ```
#[must_use]
pub fn send_level(value: ControlValue) -> Amplitude {
    Amplitude::clamped(value.normalized().get())
}

#[cfg(test)]
mod tests;
