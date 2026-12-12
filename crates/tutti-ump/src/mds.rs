//! The Mixed Data Set stack (M2-104 sections 7.9 and 7.10): a chunk header
//! ([`MixedDataHeader`]) with its fields, [`MixedDataSet`] to write a set as
//! packets and [`MixedDataAssembler`] to read one back.

mod chunk;
mod mixed_data;

pub use chunk::{MixedDataChunkSize, MixedDataChunkUmps, MixedDataHeader, MixedDataIdentity};
pub use mixed_data::{MixedDataAssembler, MixedDataPackets, MixedDataSet};
