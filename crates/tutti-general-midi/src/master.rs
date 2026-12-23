//! The initial status of the Master Volume, Fine Tuning and Coarse Tuning (General MIDI 2
//! sections 4.1 to 4.3). The messages are
//! [`tutti_universal_sysex::device_control`], and what a receiver keeps of them is
//! [`Master`].

use tutti_midi1::{U7, U14};
use tutti_universal_sysex::Recipient;
use tutti_universal_sysex::device_control::master::Master;

/// Returns `master` to General MIDI's initial status: what the All Call messages set goes back
/// to its default (Master Volume 7FH/7FH, section 4.1; Master Fine and Coarse Tuning 40H/00H,
/// sections 4.2 and 4.3; the balance centred). The scalars received on the device's own ID are
/// the device's knob and stay.
pub fn reset_to_initial_status(master: &mut Master) {
    master.set_volume(Recipient::AllCall, U14::MAX);
    master.set_balance(Recipient::AllCall, U14::CENTER);
    master.set_fine(U14::CENTER);
    master.set_coarse(const { U7::new(0x40).unwrap() });
}

#[cfg(test)]
mod tests;
