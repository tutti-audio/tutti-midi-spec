//! The slot paths Global Parameter Control names General MIDI 2's two effects by (General MIDI 2
//! sections 4.4 and 4.5): one entry whose MSB is 1. The message is
//! [`tutti_universal_sysex::device_control::global_parameter_control`], and the parameters are
//! [`reverb`](crate::reverb)'s and [`chorus`](crate::chorus)'s.

use tutti_midi1::{U7, U14};
use tutti_universal_sysex::device_control::global_parameter_control::{SlotNumber, SlotPath};

/// The Reverb's, slot `01 01` (section 4.4).
#[must_use]
pub fn reverb() -> SlotPath {
    effect(const { U7::new(1).unwrap() })
}

/// The Chorus's, slot `01 02` (section 4.5).
#[must_use]
pub fn chorus() -> SlotPath {
    effect(const { U7::new(2).unwrap() })
}

fn effect(lsb: U7) -> SlotPath {
    let slot = SlotNumber(U14::from_msb_lsb(const { U7::new(1).unwrap() }, lsb));
    // A path has room for more than one entry, so the fallback is never taken.
    SlotPath::top()
        .with_slot(slot)
        .unwrap_or_else(SlotPath::top)
}

#[cfg(test)]
mod tests;
