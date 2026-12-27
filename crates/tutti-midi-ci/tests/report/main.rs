//! The MIDI Message Report from end to end: an `Initiator` asks, a `Device` takes the inquiry,
//! a `ReportResponder` answers from a receiver, and the CI messages cross the wire as bytes.

#![cfg(feature = "receiver")]

mod responder;
mod rig;
