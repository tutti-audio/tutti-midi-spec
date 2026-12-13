#![doc = include_str!("../README.md")]
//! The MIDI 1.0 Universal System Exclusive family over `tutti-ump`, and nothing else.
//!
//! [`read()`](fn@read) parses one whole System Exclusive message as a Universal one
//! ([`Universal`]: Identity Request and Reply, General MIDI 1 On and Off and General MIDI 2 On, Master
//! Volume, Balance, Fine and Coarse Tuning, MIDI Machine Control commands
//! ([`Command`](machine_control::Command)), MIDI Show Control
//! ([`show_control`]), the Sample Dump Standard with its loop point and extended messages
//! ([`sample_dump`]), File Dump ([`file_dump`]), MTC User Bits ([`mtc::user_bits`]), notation::Message Information ([`notation`]) and MIDI Time Code cueing
//! ([`mtc::cueing`])). A Machine Control response, which only a device sends,
//! is read as [`universal::Read::MachineControlResponse`]: its
//! [`InfoField`](machine_control::InfoField)s and the device they are from. [`universal::Reader`] is an
//! instrument's edge for it: a Group's UMPs in, the messages addressed to the
//! instrument ([`DeviceId`], or the all-call) out.
//!
//! [`mtc::TimeCode::cycle`] gives a timecode's Quarter Frame pieces, and [`tuning::NonRealTime`] and
//! [`tuning::RealTime`] are the MIDI Tuning Standard's wire values.
//!
//! The crate depends on `tutti-ump` for the wire types, `tutti-midi-set` for the MTS channel mask,
//! `tutti-units` for the quantities it reads and writes (`Semitones`, `Cents`, `Seconds`) and
//! `tutti-music` for the time signature. Reading a message, writing one and pushing a UMP into a [`universal::Reader`] allocate nothing; the allocations are [`universal::Reader::new`] (its reassembly buffer, once) and the `Vec` conversions of [`tuning::KeyTable`] and [`tuning::KeyChanges`] (the serde forms). Its `serde` feature (off by default) derives serde on the
//! values a project saves, each checked as it is read back.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod bits;
pub mod controller_destination;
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
pub mod key_based;
pub mod machine_control;
pub mod mobile_phone;
pub mod mtc;
pub mod notation;
mod read;
pub mod sample_dump;
pub mod scalable_polyphony;
pub mod show_control;
pub mod tuning;
pub mod universal;
pub mod visual_control;

pub use device_id::{DeviceId, Recipient};
pub use universal::{
    Addressed, BadChecksum, Checksum, Malformation, NonRealTime, RealTime, Universal, read,
};
