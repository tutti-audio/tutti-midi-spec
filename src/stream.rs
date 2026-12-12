//! The UMP Stream and endpoint discovery (M2-104 section 7.1).
//!
//! [`Stream`] is one Stream message: an Endpoint or Function Block discovery or
//! notification, a configuration, a name or a product instance id. [`DiscoveryFilter`]
//! and [`BlockFilter`] say what a discovery asks for, [`EndpointInfoNotification`],
//! [`DeviceIdentity`] and [`FunctionBlockInfo`] are what answers it, and
//! [`StreamConfig`] sets the protocol.
//!
//! An [`Endpoint`] is the device's side of it: the Capabilities, Function Blocks and names it
//! declares, which [`Endpoint::respond`] answers a Discovery or a Stream Configuration Request
//! from, as [`Replies`] that allocate nothing.
//!
//! A name is a checked [`Name`] ([`EndpointName`], [`BlockName`], [`ProductInstanceId`]),
//! cut into packets by [`text_packets`] and read back by [`StreamTextAssembler`].

mod endpoint;
mod name;
mod text;
mod types;

pub use endpoint::{
    BlockError, Capabilities, ChangeError, Configuration, Endpoint, EndpointBuilder,
    EndpointChange, EndpointError, FunctionBlock, GroupRange, Midi1Bandwidth, Protocols, Replies,
    Response, TooManyBlocks, UiHintError,
};
pub use name::{
    BLOCK_NAME_BYTES, BlockName, ENDPOINT_NAME_BYTES, EndpointName, INSTANCE_ID_BYTES,
    InstanceIdError, Name, NameError, ProductInstanceId,
};
pub use text::{StreamText, StreamTextAssembler, TextPackets, text_packets};
pub use types::{
    BlockDirection, BlockFilter, BlockSelect, DeviceIdentity, DiscoveryFilter,
    EndpointInfoNotification, FunctionBlockCount, FunctionBlockId, FunctionBlockInfo, GroupSpan,
    Midi1Port, SoftwareRevision, Stream, StreamConfig, UiHint, UmpVersion,
};
