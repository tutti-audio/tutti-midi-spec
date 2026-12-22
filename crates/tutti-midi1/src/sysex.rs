//! System Exclusive messages (MIDI 1.0 Detailed Specification, System Exclusive Messages, Table
//! VII, Distribution of ID Numbers): the one- and three-byte [`ManufacturerId`] and the Universal
//! ids, and [`eight_bit`] data in 7-bit bytes.

pub mod eight_bit;
mod manufacturer;

pub use manufacturer::{ManufacturerId, ManufacturerIdError};

use crate::U7;

/// One byte of a System Exclusive message, as the byte-stream reader yields it (MIDI 1.0 Detailed
/// Specification, Table VII): the message is SOX `0xF0`, any number of 7-bit data bytes and EOX
/// `0xF7`, so a reader holds no buffer and a message has no length bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Byte {
    /// `0xF0`, System Exclusive start: a message begins, and an open one is dropped.
    Start,
    /// One data byte between `0xF0` and `0xF7`.
    Data(U7),
    /// `0xF7`, End of Exclusive.
    End,
}
