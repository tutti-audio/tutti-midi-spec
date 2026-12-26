//! How much the modulation wheel changes the sound: Modulation Depth Range (General MIDI 2 section
//! 3.4.4).
//!
//! The modulation wheel is CC 1 (section 3.3.2). RPN 5 sets how much a full turn does. The message
//! data is in [`tutti_midi1::parameter_number::modulation_depth_range`].

use tutti_units::{Cents, Normalized};

/// How much a full turn of the modulation wheel does before RPN 5 says otherwise: 50 cents.
///
/// A *cent* is a hundredth of a semitone. The message data is 00H/40H, +/-50 cents (section 3.4.4).
pub const DEFAULT: Cents = Cents::new(50.0);

/// Returns how deep the modulation is when the wheel is at `wheel`.
///
/// The depth grows evenly with the wheel, from none to the whole `range` at the top
/// (section 3.3.2).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::modulation_depth_range::{DEFAULT, modulation_depth};
/// use tutti_units::{Cents, Normalized};
///
/// let half = Normalized::new(0.5).unwrap();
/// assert_eq!(modulation_depth(half, DEFAULT), Cents::new(25.0));
/// ```
#[must_use]
pub fn modulation_depth(wheel: Normalized, range: Cents) -> Cents {
    range * wheel.get()
}
