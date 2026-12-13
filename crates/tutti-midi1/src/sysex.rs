//! System Exclusive ids (MIDI 1.0 Detailed Specification, Manufacturer SysEx ID Numbers): the
//! one- and three-byte [`ManufacturerId`] and the Universal ids.

mod manufacturer;

pub use manufacturer::{ManufacturerBytesError, ManufacturerId};
