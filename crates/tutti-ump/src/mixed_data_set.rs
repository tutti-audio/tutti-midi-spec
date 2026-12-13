//! Mixed Data Set messages, which carry large blocks of binary data (M2-104 sections 7.9
//! and 7.10): [`Message`] writes a set as packets and [`Assembler`] reads one back.
//! [`Header`] and [`Payload`] are the two kinds of packet.

mod chunk;
mod mfr_id;
mod mixed_data;

pub use chunk::{ChunkUmps, Header, Packet, Payload, ValidBytes};
pub use mfr_id::MfrId;
pub use mixed_data::{Assembler, Message, Packets};
