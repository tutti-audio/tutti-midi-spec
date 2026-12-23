//! Modulation Depth Range, RPN 5 (General MIDI 2 section 3.4.4), and the depth the Modulation
//! Depth controller, CC 1, reaches over it (section 3.3.2). The data of the parameter is
//! [`tutti_midi1::parameter_number::modulation_depth_range`].

use tutti_units::{Cents, Normalized};

/// What a full Modulation Wheel spans until RPN 5 says otherwise: 00H/40H, +/-50 cents
/// (General MIDI 2 section 3.4.4).
pub const DEFAULT: Cents = Cents::new(50.0);

/// The depth of modulation at wheel position `wheel` over the Modulation Depth Range `range`:
/// the range at the wheel's maximum, linear in cents (General MIDI 2 section 3.3.2).
#[must_use]
pub fn modulation_depth(wheel: Normalized, range: Cents) -> Cents {
    range * wheel.get()
}
