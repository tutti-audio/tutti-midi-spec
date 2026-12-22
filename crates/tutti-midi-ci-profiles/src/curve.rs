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
