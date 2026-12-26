//! Mixed Data Sets: large blocks of binary data with a header that says whose they are.
//!
//! A key press fits in one short message. A large file for a device does not. A *Mixed Data
//! Set* sends it in *chunks*: each is a [`Header`] packet followed by [`Payload`] packets of 14
//! bytes (M2-104 sections 7.9 and 7.10).
//!
//! # Examples
//!
//! Sending 30 bytes and reading them back:
//!
//! ```
//! use tutti_ump::Group;
//! use tutti_ump::assembler::Step;
//! use tutti_ump::midi1::data_types::U4;
//! use tutti_ump::midi1::sysex::ManufacturerId;
//! use tutti_ump::mixed_data_set::{Assembler, ChunkUmps, Message, MfrId};
//!
//! let set = Message {
//!     group: Group::MIN,
//!     mds_id: U4::new(1).unwrap(),
//!     manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
//!     device_id: 0xFFFF, // every device
//!     sub_id_1: 0,
//!     sub_id_2: 0,
//!     data: &[7; 30],
//! };
//! let mut assembler = Assembler::new([0u8; 64], 64, 1).unwrap();
//! let mut done = 0;
//! for ump in set.packets(ChunkUmps::new(8).unwrap()).unwrap() {
//!     if let Step::Complete(whole) = assembler.push(ump) {
//!         assert_eq!(whole, set);
//!         done += 1;
//!     }
//! }
//! assert_eq!(done, 1);
//! ```
//!
//! A [`Message`] writes a set as [`Packets`], and an [`Assembler`] reads one back.

mod chunk;
mod mfr_id;
mod mixed_data;

pub use chunk::{ChunkUmps, Header, Packet, Payload, ValidBytes};
pub use mfr_id::MfrId;
pub use mixed_data::{Assembler, Identity, Message, Packets, Validity, Writer, WriterError};
