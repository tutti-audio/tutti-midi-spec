//! The Property Exchange messages of MIDI-CI (M2-101 §8): the Capabilities pair and
//! the six chunked messages, each as the fields of its table: the Request ID, the
//! Header Data and the Property Data as bytes, and the chunk numbers. What the
//! Header Data and the Property Data say is M2-103's, in `tutti-midi-ci-pe`.

mod capabilities;
mod chunk;
mod flow;
mod request_ids;

pub use capabilities::{
    Capabilities, SUB_ID2_PE_CAPABILITIES_INQUIRY, SUB_ID2_PE_CAPABILITIES_REPLY,
    SUB_ID2_PE_NOTIFY, SimultaneousRequests, Version,
};
pub use chunk::{
    Chunk, ChunkError, ChunkNo, ChunkNoError, ChunkPosition, MESSAGE_OVERHEAD,
    PE_MAX_CHUNK_DATA_LEN, PE_MAX_HEADER_LEN, RequestId,
};
pub use flow::{MessageKind, Transaction};
pub use request_ids::RequestIds;
