//! System Exclusive: messages of any length whose meaning a manufacturer, or MIDI's shared
//! "universal" set, defines.
//!
//! Each starts with a manufacturer id ([`ManufacturerId`], MIDI 1.0 Table VII). [`eight_bit`] puts
//! ordinary 8-bit data into these 7-bit bytes.

pub mod eight_bit;
mod manufacturer;
mod writer;

pub use manufacturer::{ManufacturerId, ManufacturerIdError};
pub use writer::framed;

use crate::U7;

/// One piece of a System Exclusive message, as the byte-stream parser yields it.
///
/// The message is the start byte `0xF0`, any number of 7-bit data bytes, and the end byte `0xF7`
/// (MIDI 1.0 Table VII). A reader needs no buffer, and a message has no length limit.
///
/// # Examples
///
/// ```
/// use tutti_midi1::{Message, U7, data_format::Parser, sysex::Byte};
///
/// let mut parser = Parser::new();
/// let pieces: Vec<_> = parser.push_all(&[0xF0, 0x41, 0xF7]).collect();
/// assert_eq!(pieces, [
///     Message::SysEx(Byte::Start),
///     Message::SysEx(Byte::Data(U7::new(0x41).unwrap())),
///     Message::SysEx(Byte::End),
/// ]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Byte {
    /// `0xF0`: a message begins, and an open one is dropped.
    Start,
    /// One data byte between `0xF0` and `0xF7`.
    Data(U7),
    /// `0xF7`, End of Exclusive.
    End,
}
