//! The pieces the Property Data of the standard Resources are made of: ranged
//! numbers, limited text, the closed sets of their enumerated properties, the
//! manufacturer-specific properties, and the reader of an object's properties.

use std::fmt;
use std::num::TryFromIntError;
use tutti_units::OutOfRange;
use tutti_units::Unit;

use tutti_midi1::channel_voice::ControllerNumber;
use tutti_midi1::sysex::ManufacturerBytesError;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::channel_voice::Bank;
use tutti_ump::{Address, MidiGroup};

use tutti_midi_derive::{CheckedText, TextEnum, WireEnum};

use crate::resource::controllers::{ControllerIndexError, ControllerListError};
use crate::resource::resource_list::EntryError;
use tutti_midi_ci::{PeJson, PeJsonError, PeObject};
use tutti_midi_ci::{PeTextError, PropertyName, PropertyNameError, UnlistedTextError};

mod enums;
mod errors;
mod extensions;
mod readers;
mod scalars;
mod values;

pub use enums::*;
pub use errors::*;
pub use extensions::*;
pub(crate) use readers::*;
pub(crate) use scalars::*;
pub use values::*;

#[cfg(test)]
mod tests;
