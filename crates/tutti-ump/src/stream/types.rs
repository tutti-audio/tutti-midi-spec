//! The UMP Stream messages (M2-104 section 7.1): the Endpoint and Function Block
//! discovery and configuration messages and the values they carry.

use crate::discovery::{Capabilities, Protocols};
use crate::function_block;
use crate::stream;

use crate::Form;
use crate::reserved::MaybeReserved;
use crate::reserved::Reserved;
use crate::stream::Protocol;
use tutti_midi1::device_inquiry::IdentityReply;

/// A UMP version (Table 5).
///
/// Versions are ordered by major, then minor: a device that receives an
/// Endpoint Discovery compares the version it carries with its own to choose
/// how much of the message it reads (section 7.1.1).
///
/// ```
/// use tutti_ump::stream::UmpVersion;
///
/// assert!(UmpVersion { major: 1, minor: 0 } < UmpVersion::V1_1);
/// assert!(UmpVersion { major: 1, minor: 255 } < UmpVersion { major: 2, minor: 0 });
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UmpVersion {
    /// Major. Declared first, so it orders before the minor.
    pub major: u8,
    /// Minor.
    pub minor: u8,
}

/// The version as M2-104 writes it: `1.1`.
impl core::fmt::Display for UmpVersion {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

impl UmpVersion {
    /// UMP 1.1, the version of M2-104 v1.1 (Table 5).
    pub const V1_1: Self = Self { major: 1, minor: 1 };
}

/// Which notifications an Endpoint Discovery asks for (section 7.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DiscoveryFilter {
    /// Endpoint Info.
    pub endpoint_info: bool,
    /// Device Identity.
    pub device_identity: bool,
    /// Endpoint Name.
    pub endpoint_name: bool,
    /// Product Instance Id.
    pub product_instance_id: bool,
    /// Stream Configuration.
    pub stream_configuration: bool,
}

impl DiscoveryFilter {
    /// Every notification: all five bits of the Filter bitmap set, `e`, `d`, `n`, `i` and
    /// `s` (section 7.1.1: "Each bit set will result in an individual reply").
    pub const ALL: Self = Self {
        endpoint_info: true,
        device_identity: true,
        endpoint_name: true,
        product_instance_id: true,
        stream_configuration: true,
    };
}

/// The description an Endpoint gives of itself: its UMP version, the number of Function
/// Blocks, the Protocols it supports, and whether it supports JR Timestamps (Endpoint
/// Info Notification, M2-104 section 7.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EndpointInfo {
    /// The UMP version.
    pub version: UmpVersion,
    /// The Function Blocks never change.
    pub static_function_blocks: bool,
    /// How many Function Blocks: `0..=32` is defined, a `33..=127` read from
    /// the wire is a [`MaybeReserved::Reserved`].
    pub number_of_function_blocks: MaybeReserved<function_block::Count>,
    /// The Protocols it supports (the `M2` and `M1` bits); `None` when neither bit is set.
    pub protocols: Option<Protocols>,
    /// Receives JR Timestamps.
    pub rx_jr: bool,
    /// Transmits JR Timestamps.
    pub tx_jr: bool,
}

/// The payload of Stream Configuration Request and Notification.
///
/// M2-104 sections 7.1.6.2 and 7.1.6.3 (Stream Configuration Request and Notification).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Configuration {
    /// The protocol.
    pub protocol: MaybeReserved<Protocol>,
    /// Receive JR Timestamps.
    pub rx_jr: bool,
    /// Transmit JR Timestamps.
    pub tx_jr: bool,
}

impl stream::Configuration {
    /// The MIDI 1.0 Protocol with no JR Timestamps either way (section 7.1.6.2: Protocol `0x01`,
    /// RXJR and TXJR clear).
    pub const MIDI1: Self = Self {
        protocol: MaybeReserved::Value(Protocol::Midi1),
        rx_jr: false,
        tx_jr: false,
    };

    /// Returns this configuration restricted to what `capabilities` supports: the requested
    /// Protocol if it is supported, otherwise the other one, and a JR Timestamp direction
    /// only where the Endpoint supports it. A reserved Protocol is treated as no
    /// preference, so it becomes MIDI 2.0 when that is supported. A sender that has read
    /// an Endpoint's Endpoint Info asks only for what it declared (M2-104 section 7.1.6.1,
    /// steps 1 and 2).
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Protocols};
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_ump::stream::Protocol;
    ///
    /// let wanted = tutti_ump::stream::Configuration { protocol: MaybeReserved::Value(Protocol::Midi2), rx_jr: true, tx_jr: true };
    /// let midi1_only = Capabilities::builder(Protocols::Midi1).transmit_jr_timestamps(true).build();
    /// assert_eq!(
    ///     wanted.within(midi1_only),
    ///     tutti_ump::stream::Configuration { protocol: MaybeReserved::Value(Protocol::Midi1), rx_jr: false, tx_jr: true }
    /// );
    /// ```
    #[must_use]
    pub const fn within(self, capabilities: Capabilities) -> Self {
        let protocols = capabilities.protocols();
        let protocol = match self.protocol {
            MaybeReserved::Value(Protocol::Midi1) if protocols.contains(Protocol::Midi1) => {
                Protocol::Midi1
            }
            _ if protocols.contains(Protocol::Midi2) => Protocol::Midi2,
            _ => Protocol::Midi1,
        };
        Self {
            protocol: MaybeReserved::Value(protocol),
            rx_jr: self.rx_jr && capabilities.can_receive_jr_timestamps(),
            tx_jr: self.tx_jr && capabilities.can_transmit_jr_timestamps(),
        }
    }
}

/// Which Function Block a Discovery asks about (section 7.1.7). A number above 31
/// other than `0xFF` is a [`MaybeReserved::Reserved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BlockSelect {
    /// One block.
    One(function_block::Number),
    /// All of them (`0xFF`).
    All,
}

impl TryFrom<u8> for BlockSelect {
    type Error = Reserved;

    /// The selection a byte names: a block number `0..=31`, or `0xFF` for all;
    /// any other value is the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match (raw, function_block::Number::new(raw)) {
            (0xFF, _) => Ok(Self::All),
            (_, Some(id)) => Ok(Self::One(id)),
            (n, None) => Err(Reserved::from_wire(n)),
        }
    }
}

impl From<BlockSelect> for u8 {
    fn from(select: BlockSelect) -> u8 {
        match select {
            BlockSelect::One(id) => id.get(),
            BlockSelect::All => 0xFF,
        }
    }
}

/// Which notifications a Function Block Discovery asks for.
///
/// M2-104 section 7.1.7 (Function Block Discovery Message: the Filter Bitmap field).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BlockFilter {
    /// Function Block Info.
    pub info: bool,
    /// Function Block Name.
    pub name: bool,
}

impl BlockFilter {
    /// Both notifications: the `i` and `n` bits of the Filter bitmap set (section 7.1.7).
    pub const ALL: Self = Self {
        info: true,
        name: true,
    };
}

/// An Endpoint Discovery (section 7.1.1): what the sender asks an Endpoint to report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EndpointDiscovery {
    /// The sender's UMP version.
    pub version: UmpVersion,
    /// What it asks for.
    pub filter: DiscoveryFilter,
}

/// A Function Block Discovery (section 7.1.7): which block it asks about and what it asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FunctionBlockDiscovery {
    /// The block asked about.
    pub block: MaybeReserved<BlockSelect>,
    /// What it asks for.
    pub filter: BlockFilter,
}

/// One packet of a name message that is longer than a packet: an Endpoint Name or a
/// Product Instance Id (M2-104 sections 7.1.4 and 7.1.5). It holds 14 bytes, zero-padded,
/// and the packet's place in the message ([`text_packets`](crate::stream::text_packets)
/// makes them, and [`TextAssembler`](crate::stream::TextAssembler) joins them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Packet {
    /// The packet's place in the message.
    pub form: Form,
    /// The bytes.
    pub bytes: [u8; 14],
}

/// One packet of a Function Block Name Notification (section 7.1.9): 13 UTF-8 bytes, zero-padded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FunctionBlockNamePacket {
    /// Which block.
    pub block: MaybeReserved<function_block::Number>,
    /// The packet's place.
    pub form: Form,
    /// The bytes.
    pub bytes: [u8; 13],
}

/// A UMP Stream message (M2-104 section 7.1). These messages are about the Endpoint as a
/// whole, so they carry no Group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::Stream;
/// use tutti_ump::{Message, Ump};
///
/// let packet = Ump::from(Stream::StartOfClip);
/// assert_eq!(packet.decode(), Ok(Message::Stream(Stream::StartOfClip)));
/// ```
pub enum Stream {
    /// Endpoint Discovery.
    EndpointDiscovery(EndpointDiscovery),
    /// Endpoint Info Notification.
    EndpointInfo(EndpointInfo),
    /// Device Identity Notification.
    DeviceIdentity(IdentityReply),
    /// Endpoint Name Notification: 14 UTF-8 bytes, zero-padded.
    EndpointName(Packet),
    /// Product Instance Id Notification: 14 ASCII bytes, zero-padded.
    ProductInstanceId(Packet),
    /// Stream Configuration Request.
    ConfigurationRequest(stream::Configuration),
    /// Stream Configuration Notification.
    ConfigurationNotification(stream::Configuration),
    /// Function Block Discovery.
    FunctionBlockDiscovery(FunctionBlockDiscovery),
    /// Function Block Info Notification.
    FunctionBlockInfo(function_block::Info),
    /// Function Block Name Notification.
    FunctionBlockName(FunctionBlockNamePacket),
    /// Start of Clip.
    StartOfClip,
    /// End of Clip.
    EndOfClip,
}
