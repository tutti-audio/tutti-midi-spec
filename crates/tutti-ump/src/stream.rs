//! UMP Stream messages: how two MIDI 2.0 devices find out what each other can do.
//!
//! Before a computer sends a keyboard any notes, it can ask it what it is: its name, which
//! version of the packet format it speaks, and which parts it has. Each end of such a
//! connection is an *Endpoint*. These questions and answers are *UMP Stream* messages (M2-104
//! section 7.1).
//!
//! # Examples
//!
//! A name too long for one packet is sent in several, and joined again:
//!
//! ```
//! use tutti_ump::stream::{Packet, Stream, Text, TextAssembler, text_packets};
//!
//! let mut assembler = TextAssembler::new();
//! let mut done = None;
//! // An Endpoint Name carries 14 bytes to a packet.
//! for (form, bytes) in text_packets::<14>(b"Example Grand Piano 88") {
//!     done = assembler.push(Stream::EndpointName(Packet { form, bytes })).or(done);
//! }
//! let Some(Text::EndpointName(name)) = done else { unreachable!() };
//! assert_eq!(name.as_str(), "Example Grand Piano 88");
//! ```
//!
//! # Which type do you need?
//!
//! **To read or write one message**, use [`Stream`].
//!
//! **To say what you are asking for**, use [`DiscoveryFilter`] or [`BlockFilter`].
//!
//! **To answer**, use [`EndpointInfo`],
//! [`IdentityReply`](crate::midi1::device_inquiry::IdentityReply) and
//! [`function_block::Info`](crate::function_block::Info). A *Function Block* is one part of a
//! device, such as one keyboard of two.
//!
//! **To choose between MIDI 1.0 and 2.0**, use [`Configuration`] and [`Protocol`].
//!
//! **To send a name**, check it as an [`EndpointName`], a [`FunctionBlockName`] or a
//! [`ProductInstanceId`] (a serial number). Cut it with [`text_packets`] and read it back with
//! [`TextAssembler`].
//!
//! To have the whole exchange done for you, see [`discovery`](crate::discovery).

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
