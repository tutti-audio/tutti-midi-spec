//! The Controlled Device of MIDI Machine Control: the end that is told to play, stop and locate.
//!
//! A *controller* (a desk, a sequencer) sends commands and reads back *information fields*; a
//! [`ControlledDevice`] takes the commands, keeps the fields and answers. The application moves
//! its transport and says what the transport does.
//!
//! The specification is RP-013. The messages themselves are read and written by
//! `tutti-universal-sysex`.
//!
//! # Using it
//!
//! Give the device each received message, then take its [`Output`]s until there are none:
//!
//! ```
//! use tutti_machine_control::{Config, ControlledDevice, Output};
//! use tutti_ump::{Instant, sysex7};
//! use tutti_universal_sysex::{DeviceId, read};
//!
//! let mut device = ControlledDevice::new(Config::new(DeviceId::new(5).unwrap()));
//! // READ of the COMMAND ERROR LEVEL.
//! let bytes = [0xF0, 0x7F, 0x05, 0x06, 0x42, 0x01, 0x44, 0xF7];
//! let message = read(sysex7::Message::try_from(&bytes[..])?);
//! device.receive(&message, Instant::from_micros(0))?;
//! let Some(Output::Send(response)) = device.poll() else {
//!     panic!("a response");
//! };
//! assert_eq!(response.as_bytes(), [0x7F, 0x05, 0x07, 0x44, 0x01, 0x00]);
//! assert_eq!(device.poll(), None);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Record
//!
//! A device with [tracks](Config::with_tracks) keeps the record, rehearse and record-pause rules
//! and says what records with [`Output::Record`]. An application that records by rules of its
//! own gives the device [record commands](Config::with_record_commands) instead, and is handed
//! each as an [`Output::RecordCommand`]. A device with neither has no record.
//!
//! # Procedures and events
//!
//! With room for them ([`Config::with_procedures`], [`Config::with_events`]) a controller can
//! leave commands in the device: a procedure runs by name, and an event runs its command when the
//! time code the application reports reaches its time. Their commands are carried out by
//! [`poll`](ControlledDevice::poll) as any other, ahead of those waiting.
//!
//! # Time code generator and MIDI Time Code
//!
//! A device [with a generator](Config::with_generator) counts time code of its own: run, stop and
//! copy/jam from the selected time code or the master code. One
//! [with a time code output](Config::with_time_code_output) sends MIDI Time Code of the source the
//! controller chooses, handing each packet over as an [`Output::TimeCode`] with the instant it is
//! due. Both need [`on_timeout`](ControlledDevice::on_timeout) to be called at each
//! [`deadline`](ControlledDevice::deadline).
//!
//! # Order, and what is never lost
//!
//! Commands wait in the order they arrived, and [`poll`](ControlledDevice::poll) carries the next
//! one out when what the one before asked has been taken. So a command is never lost inside the
//! device. A message there is no room for is refused whole, by
//! [`receive`](ControlledDevice::receive).

#![no_std]

extern crate alloc;

mod config;
mod device;
mod errors;
mod generate;
mod groups;
mod motion;
mod record;
mod registers;
mod stored;
mod support;
mod updates;

pub use config::{Config, TimeCodeReader};
pub use device::{ControlledDevice, Output, QueueFull};
pub use motion::Motion;
pub use record::{RecordCommand, Recording};
