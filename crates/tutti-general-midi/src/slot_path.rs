//! Where a message reaches the shared reverb and chorus (General MIDI 2 sections 4.4 and 4.5).
//!
//! Global Parameter Control, a message of
//! [`tutti_universal_sysex::device_control::global_parameter_control`], names an effect by a *slot
//! path*. The settings it changes are those of [`reverb`](crate::reverb) and
//! [`chorus`](crate::chorus).

use tutti_midi1::{U7, U14};
use tutti_universal_sysex::device_control::global_parameter_control::{SlotNumber, SlotPath};

/// Returns the address of the reverb: slot `01 01` (section 4.4).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::slot_path;
///
/// assert_ne!(slot_path::reverb(), slot_path::chorus());
/// ```
#[must_use]
pub fn reverb() -> SlotPath {
    effect(const { U7::new(1).unwrap() })
}

/// Returns the address of the chorus: slot `01 02` (section 4.5).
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
