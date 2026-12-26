//! Numbers wider or narrower than one data byte (MIDI 1.0 Detailed Specification, Data Types).
//!
//! The common ones are [`U7`](crate::U7) and [`U14`](crate::U14). Here are the 4-bit nibble of MIDI
//! Time Code, the 21- and 28-bit values of three and four data bytes, and [`DataBytes`], a number
//! over any count of bytes.

pub use crate::data_bytes::DataBytes;
pub use crate::values::{U4, U21, U28};
