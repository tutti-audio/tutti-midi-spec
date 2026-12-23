#![doc = include_str!("../README.md")]
//!
//! [`read()`](fn@read) parses one whole System Exclusive message into a [`Read`]; the
//! messages of the family are the variants of [`Universal`], with a module for each kind
//! ([`machine_control`], [`show_control`], [`sample_dump`], [`file_dump`], [`mtc`], [`notation_information`],
//! [`tuning`] and the others below). [`universal::Reader`] reads them from a stream of UMP packets
//! for one device ID. [`Addressed::payload`] writes a message back.
//!
//! A Machine Control response, which only a device sends, is read as
//! [`Read::MachineControlResponse`] with its
//! [`InformationField`](machine_control::InformationField)s and the device they are from.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod bits;
pub mod controller_destination_setting;
mod cursor;
pub mod device_control;
mod device_id;
pub mod dls;
pub mod file_dump;
pub mod file_reference;
pub mod general_information;
pub mod gm;
mod grammar;
mod inline_list;
pub mod key_based_instrument_control;
pub mod machine_control;
pub mod mobile_phone_control;
pub mod mtc;
pub mod notation_information;
mod read;
#[cfg(feature = "receiver")]
pub mod receiver;
pub mod sample_dump;
pub mod scalable_polyphony;
pub mod show_control;
pub mod tuning;
pub mod universal;
pub mod visual_control;

pub use device_id::{DeviceId, Recipient};
pub use universal::{Addressed, Read, Universal, read};
