//! The gain curve that a controller value sets under the Drawbar Organ and Default Drum
//! Note Map Profiles, which the two modules share.

use tutti_ump::midi2::ControlValue;
use tutti_units::{Db, Normalized, Real, RoundFrom};

/// The gain that a volume controller value sets: `40 * log10(value / 0xFFFFFFFF)` dB
/// (M2-125 §5.1, M2-121 §5.1.3).
pub(crate) fn volume_gain(value: ControlValue) -> Db {
    // `log10(0)` is `-inf`, which `Db` carries as silence.
    Db::new(40.0 * Real::log10(Normalized::round_from(value).get()))
}

#[cfg(test)]
mod tests;

/// The controller value that sets `gain` on the curve of [`volume_gain`]; `None` for a gain
/// above 0 dB, which no value sets, and for NaN.
pub(crate) fn volume_value(gain: Db) -> Option<ControlValue> {
    if gain.get().is_nan() || gain.get() > 0.0 {
        return None;
    }
    // `10^(dB / 40)` is the amplitude of half the level.
    let fraction = Db::new(gain.get() / 2.0).to_amplitude().get();
    Some(ControlValue::round_from(Normalized::clamped(fraction)))
}
