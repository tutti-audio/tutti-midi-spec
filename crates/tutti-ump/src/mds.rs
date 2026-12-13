//! The Mixed Data Set stack (M2-104 sections 7.9 and 7.10): a chunk header
//! ([`Header`]) with its fields, [`MixedDataSet`] to write a set as
//! packets and [`Assembler`] to read one back.

mod chunk;
mod mfr_id;
mod mixed_data;

pub use chunk::{ChunkSize, ChunkUmps, Header, Identity, Packet, Payload};
pub use mfr_id::MfrId;
pub use mixed_data::{Assembler, MixedDataSet, Packets};
