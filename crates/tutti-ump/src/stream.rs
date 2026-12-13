//! The UMP Stream and endpoint discovery (M2-104 section 7.1).
//!
//! [`Stream`] is one Stream message: an Endpoint or Function Block discovery or
//! notification, a configuration, a name or a product instance id. [`DiscoveryFilter`]
//! and [`BlockFilter`] say what a discovery asks for, [`EndpointInfo`],
//! [`DeviceIdentity`](crate::midi1::identity::DeviceIdentity) and [`function_block::Info`](crate::function_block::Info) are what answers it, and
//! [`Configuration`] sets the protocol.
//!
//! An [`Endpoint`](crate::discovery::Endpoint) is the device's side of it: the Capabilities, Function Blocks and names it
//! declares, which [`Endpoint::respond`](crate::discovery::Endpoint::respond) answers a Discovery or a Stream Configuration Request
//! from, as [`Replies`](crate::discovery::Replies) that allocate nothing, and an [`crate::discovery::Reader`] reads a peer's back into one.
//!
//! A name is a checked [`Name`] ([`EndpointName`], [`BlockName`], [`ProductInstanceId`]),
//! cut into packets by [`text_packets`] and read back by [`TextAssembler`].

mod name;
mod protocol;
mod text;
mod types;

pub use name::{
    BLOCK_NAME_BYTES, BlockName, ENDPOINT_NAME_BYTES, EndpointName, INSTANCE_ID_BYTES,
    InstanceIdError, Name, NameError, ProductInstanceId,
};
pub use protocol::Protocol;
pub use text::{Text, TextAssembler, TextPackets, text_packets};
pub use types::{
    BlockDiscovery, BlockFilter, BlockNameChunk, BlockSelect, Chunk, Configuration,
    DiscoveryFilter, EndpointDiscovery, EndpointInfo, Stream, UmpVersion,
};
