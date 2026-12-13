//! System Exclusive ids (MIDI 1.0 Detailed Specification, Manufacturer SysEx ID Numbers): the
//! one- and three-byte [`ManufacturerId`] and the Universal ids.

mod manufacturer;

pub use manufacturer::{ManufacturerBytesError, ManufacturerId};

use crate::U7;

/// One byte of a System Exclusive message, as the byte-stream reader yields it: the message is
/// `0xF0`, any number of 7-bit data bytes and `0xF7`, so a reader holds no buffer and a message
/// has no length bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Byte {
    /// `0xF0`, System Exclusive start: a message begins, and an open one is dropped.
    Start,
    /// One data byte between `0xF0` and `0xF7`.
    Data(U7),
    /// `0xF7`, End of Exclusive.
    End,
}
