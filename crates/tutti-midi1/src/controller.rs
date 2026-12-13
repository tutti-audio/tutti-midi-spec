//! The MIDI 1.0 controllers (MIDI 1.0 Detailed Specification, Control Change Messages and
//! Registered and Non-Registered Parameter Numbers): the controller numbers and their named
//! constants, and the RPN and NRPN a Data Entry addresses.

mod number;
mod parameter_number;

pub use number::ControllerNumber;
pub use parameter_number::{Nrpn, RegisteredData, Rpn};
