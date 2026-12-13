//! The Property Exchange messages of MIDI-CI (M2-101 §8): the Capabilities pair and
//! the six chunked messages, each as the fields of its table: the Request ID, the
//! Header Data and the Property Data as bytes, and the chunk numbers. What the
//! Header Data and the Property Data say is M2-103's, in `tutti-midi-ci-pe`.

mod capabilities;
mod chunk;
mod flow;
mod request_ids;

pub use capabilities::{
    PeCapabilities, PeCiMessage, PeVersion, SUB_ID2_PE_CAPABILITIES_INQUIRY,
    SUB_ID2_PE_CAPABILITIES_REPLY, SUB_ID2_PE_NOTIFY, SimultaneousRequests,
};
pub use chunk::{
    ChunkNo, ChunkPosition, ChunkTotal, MESSAGE_OVERHEAD, NoChunkZero, PE_MAX_CHUNK_DATA_LEN,
    PE_MAX_HEADER_LEN, PeChunk, PeChunkError, PeRequestId,
};
pub use flow::{PeMessageKind, PeTransaction};
pub use request_ids::RequestIds;
