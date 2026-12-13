//! The UMP Stream messages (M2-104 section 7.1): how two UMP devices find out what each
//! other can do.
//!
//! [`Stream`] is one message. The values inside the messages are here too:
//! [`DiscoveryFilter`] and [`BlockFilter`] say what a discovery asks for,
//! [`EndpointInfo`], [`IdentityReply`](crate::midi1::device_inquiry::IdentityReply) and
//! [`function_block::Info`](crate::function_block::Info) are what answers it, and
//! [`Configuration`] sets the protocol. To act on these messages, see
//! [`discovery`](crate::discovery).
//!
//! A name is a checked [`Name`] ([`EndpointName`], [`FunctionBlockName`], [`ProductInstanceId`]),
//! cut into packets by [`text_packets`] and read back by [`TextAssembler`].

mod name;
mod protocol;
mod text;
mod types;

pub use name::{
    ENDPOINT_NAME_BYTES, EndpointName, FUNCTION_BLOCK_NAME_BYTES, FunctionBlockName,
    InstanceIdError, Name, NameError, PRODUCT_INSTANCE_ID_BYTES, ProductInstanceId,
};
pub use protocol::Protocol;
pub use text::{Text, TextAssembler, TextPackets, text_packets};
pub use types::{
    BlockFilter, BlockSelect, Configuration, DiscoveryFilter, EndpointDiscovery, EndpointInfo,
    FunctionBlockDiscovery, FunctionBlockNamePacket, Packet, Stream, UmpVersion,
};
