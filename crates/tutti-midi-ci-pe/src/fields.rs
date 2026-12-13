//! The pieces the Property Data of the standard Resources are made of: ranged
//! numbers, limited text, the closed sets of their enumerated properties, the
//! manufacturer-specific properties, and the reader of an object's properties.

use std::fmt;
use std::num::TryFromIntError;
use tutti_units::OutOfRange;
use tutti_units::Unit;

use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::sysex::ManufacturerIdError;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::channel_voice::Bank;
use tutti_ump::{Address, MidiGroup};

use tutti_midi_derive::{CheckedText, TextEnum};

use crate::encoding::MutualError;
use crate::header::{self, JsonError};
use crate::header::{PropertyName, PropertyNameError};
use crate::kind::CanSetError;
use crate::resource::controllers::{ControllerIndexError, ControllerListError};
use crate::resource::links::{ConfirmIconError, ConfirmTypeError};
use crate::resource::resource_list::EntryError;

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
