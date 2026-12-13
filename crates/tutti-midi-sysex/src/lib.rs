#![doc = include_str!("../README.md")]
//! The MIDI 1.0 Universal System Exclusive family over `tutti-ump`, and nothing else.
//!
//! [`read()`](fn@read) parses one whole System Exclusive message as a Universal one
//! ([`Universal`]: Identity Request and Reply, General MIDI 1 On and Off and General MIDI 2 On, Master
//! Volume, Balance, Fine and Coarse Tuning, MIDI Machine Control commands
//! ([`MmcCommand`](machine_control::MmcCommand)), MIDI Show Control
//! ([`show_control`]), the Sample Dump Standard with its loop point and extended messages
//! ([`sample_dump`]), File Dump ([`file_dump`]), MTC User Bits ([`mtc_user_bits`]), Notation Information ([`notation`]) and MIDI Time Code cueing
//! ([`mtc_cueing`])). A Machine Control response, which only a device sends,
//! is read as [`UniversalRead::MachineControlResponse`]: its
//! [`MmcInfoField`](machine_control::MmcInfoField)s and the device they are from. [`UniversalReader`] is an
//! instrument's edge for it: a Group's UMPs in, the messages addressed to the
//! instrument ([`SysexDeviceId`], or the all-call) out.
//!
//! [`MtcTimeCode::cycle`] gives a timecode's Quarter Frame pieces, and [`TuningMessage`] and
//! its types are the MIDI Tuning Standard's wire values.
//!
//! The crate depends on `tutti-ump` for the wire types, `tutti-midi-set` for the MTS channel mask,
//! `tutti-units` for the quantities it reads and writes (`Semitones`, `Cents`, `Seconds`) and
//! `tutti-music` for the time signature. Reading a message, writing one and pushing a UMP into a [`UniversalReader`] allocate nothing; the allocations are [`UniversalReader::new`] (its reassembly buffer, once) and the `Vec` conversions of [`KeyTable`] and [`KeyChanges`] (the serde forms). Its `serde` feature (off by default) derives serde on the
//! values a project saves, each checked as it is read back.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod bits;
pub mod controller_destination;
mod cursor;
mod device_id;
pub mod dls;
pub mod file_dump;
pub mod file_reference;
pub mod global_parameter;
mod grammar;
mod inline_list;
pub mod key_based;
pub mod machine_control;
pub mod mobile_phone;
mod mtc;
pub mod mtc_cueing;
pub mod mtc_user_bits;
pub mod notation;
mod read;
pub mod sample_dump;
pub mod scalable_polyphony;
pub mod show_control;
mod tuning;
mod universal;
pub mod visual_control;

pub use device_id::{Addressee, Recipient, SysexDeviceId};
pub use mtc::{
    MtcLabels, MtcRate, MtcRateError, MtcTimeCode, QuarterFrame, QuarterFrameCycle,
    QuarterFramePiece,
};
pub use tuning::{
    KeyChange, KeyChanges, KeyTable, MAX_KEY_CHANGES, OctaveOffsets, TuningFrequency,
    TuningListError, TuningMessage, TuningName,
};
pub use universal::{
    Addressed, BadChecksum, Checksum, GeneralMidiMode, Heard, IDENTITY_REQUEST, Malformation,
    Timing, UNIVERSAL_MAX_PAYLOAD, Universal, UniversalError, UniversalPayload, UniversalRead,
    UniversalReader, read,
};
