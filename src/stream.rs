//! The UMP Stream and endpoint discovery (M2-104 section 7.1).
//!
//! [`Stream`] is one Stream message: an Endpoint or Function Block discovery or
//! notification, a configuration, a name or a product instance id. [`DiscoveryFilter`]
//! and [`BlockFilter`] say what a discovery asks for, [`EndpointInfoNotification`],
//! [`DeviceIdentity`] and [`FunctionBlockInfo`] are what answers it, and
//! [`StreamConfig`] sets the protocol.
//!
//! A name is a checked [`Name`] ([`EndpointName`], [`BlockName`], [`ProductInstanceId`]),
//! cut into packets by [`text_packets`] and read back by [`StreamTextAssembler`].
//! [`read_function_block`] and [`read_protocol`] read what an operating system reports of
//! an endpoint as the decoder reads the wire.

mod function_block_set;
mod name;
mod os;
mod text;
mod types;

pub use function_block_set::{FunctionBlockSet, FunctionBlockSetIter};
pub use name::{
    BLOCK_NAME_BYTES, BlockName, ENDPOINT_NAME_BYTES, EndpointName, INSTANCE_ID_BYTES,
    InstanceIdError, Name, ProductInstanceId,
};
pub use os::{OsFunctionBlock, read_function_block, read_protocol};
pub use text::{StreamText, StreamTextAssembler, TextPackets, text_packets};
pub use types::{
    BlockDirection, BlockFilter, BlockSelect, DeviceIdentity, DiscoveryFilter,
    EndpointInfoNotification, FunctionBlockCount, FunctionBlockId, FunctionBlockInfo, GroupSpan,
    Midi1Port, SoftwareRevision, SoftwareRevisionError, Stream, StreamConfig, UiHint, UmpVersion,
};
