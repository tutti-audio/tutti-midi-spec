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

/// A version of the UMP format, such as 1.1.
///
/// Versions order by major, then minor. A device that receives an Endpoint Discovery compares
/// the sender's version with its own to choose how much of the message to read (M2-104 section
/// 7.1.1 and Table 5).
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::UmpVersion;
///
/// assert!(UmpVersion { major: 1, minor: 0 } < UmpVersion::V1_1);
/// assert!(UmpVersion { major: 1, minor: 255 } < UmpVersion { major: 2, minor: 0 });
/// assert_eq!(UmpVersion::V1_1.to_string(), "1.1");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UmpVersion {
    /// The number before the point. Declared first, so it orders first.
    pub major: u8,
    /// The number after the point.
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

/// Which answers an Endpoint Discovery asks for.
///
/// An *Endpoint* is one end of a MIDI 2.0 connection. Each `true` field gets its own reply
/// (M2-104 section 7.1.1).
///
/// # Examples
///
/// Asking for the name only:
///
/// ```
/// use tutti_ump::stream::DiscoveryFilter;
///
/// let none = DiscoveryFilter {
///     endpoint_info: false,
///     device_identity: false,
///     endpoint_name: false,
///     product_instance_id: false,
///     stream_configuration: false,
/// };
/// let name_only = DiscoveryFilter { endpoint_name: true, ..none };
/// assert_ne!(name_only, DiscoveryFilter::ALL);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DiscoveryFilter {
    /// Ask for the [`EndpointInfo`].
    pub endpoint_info: bool,
    /// Ask who made the device and which model it is.
    pub device_identity: bool,
    /// Ask for its name.
    pub endpoint_name: bool,
    /// Ask for its Product Instance Id, which is like a serial number.
    pub product_instance_id: bool,
    /// Ask which Protocol is in use now.
    pub stream_configuration: bool,
}

impl DiscoveryFilter {
    /// Asks for all five answers: the `e`, `d`, `n`, `i` and `s` bits of the Filter bitmap (section
    /// 7.1.1: "Each bit set will result in an individual reply").
    pub const ALL: Self = Self {
        endpoint_info: true,
        device_identity: true,
        endpoint_name: true,
        product_instance_id: true,
        stream_configuration: true,
    };
}

/// What an Endpoint says it can do.
///
/// This is the Endpoint Info Notification (M2-104 section 7.1.2).
///
/// # Examples
///
/// ```
/// use tutti_ump::discovery::Protocols;
/// use tutti_ump::function_block::Count;
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_ump::stream::{EndpointInfo, Stream, UmpVersion};
/// use tutti_ump::Ump;
///
/// // One part that never changes, MIDI 2.0 only, no timestamps.
/// let info = EndpointInfo {
///     version: UmpVersion::V1_1,
///     static_function_blocks: true,
///     number_of_function_blocks: MaybeReserved::Value(Count::new(1).unwrap()),
///     protocols: Some(Protocols::Midi2),
///     rx_jr: false,
///     tx_jr: false,
/// };
/// let packet = Ump::from(Stream::EndpointInfo(info));
/// assert_eq!(packet.words().len(), 4);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EndpointInfo {
    /// The version of the UMP format it speaks.
    pub version: UmpVersion,
    /// `true` if its Function Blocks, the parts of the device, never change.
    pub static_function_blocks: bool,
    /// How many Function Blocks it has: 0 to 32. A number from 33 to 127 read from a packet is
    /// [`MaybeReserved::Reserved`].
    pub number_of_function_blocks: MaybeReserved<function_block::Count>,
    /// The Protocols it supports (the `M2` and `M1` bits); `None` if it claims neither.
    pub protocols: Option<Protocols>,
    /// It can receive Jitter Reduction (JR) timestamps, which smooth out uneven delivery times.
    pub rx_jr: bool,
    /// It can send JR timestamps.
    pub tx_jr: bool,
}

/// Which Protocol to use, and whether to send timestamps.
///
/// It is what a Stream Configuration Request asks for, and what the Notification reports
/// (M2-104 sections 7.1.6.2 and 7.1.6.3).
///
/// # Examples
///
/// ```
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_ump::stream::{Configuration, Protocol, Stream};
/// use tutti_ump::Ump;
///
/// let wanted = Configuration {
///     protocol: MaybeReserved::Value(Protocol::Midi2),
///     rx_jr: false,
///     tx_jr: false,
/// };
/// let request = Ump::from(Stream::ConfigurationRequest(wanted));
/// assert_eq!(request.words().len(), 4);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Configuration {
    /// The Protocol.
    pub protocol: MaybeReserved<Protocol>,
    /// Receive Jitter Reduction (JR) timestamps.
    pub rx_jr: bool,
    /// Send JR timestamps.
    pub tx_jr: bool,
}

impl stream::Configuration {
    /// The MIDI 1.0 Protocol with no timestamps either way: Protocol `0x01`, the `RXJR` and `TXJR`
    /// bits clear (M2-104 section 7.1.6.2).
    pub const MIDI1: Self = Self {
        protocol: MaybeReserved::Value(Protocol::Midi1),
        rx_jr: false,
        tx_jr: false,
    };

    /// Returns this configuration cut down to what `capabilities` supports.
    ///
    /// The requested Protocol is kept if supported, otherwise the other one is chosen. A reserved
    /// Protocol counts as no preference, so it becomes MIDI 2.0 if that is supported. A timestamp
    /// direction stays on only where the Endpoint supports it.
    ///
    /// A sender that has read an Endpoint Info asks only for what it lists (M2-104 section 7.1.6.1,
    /// steps 1 and 2).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Protocols};
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_ump::stream::{Configuration, Protocol};
    ///
    /// let wanted = Configuration {
    ///     protocol: MaybeReserved::Value(Protocol::Midi2),
    ///     rx_jr: true,
    ///     tx_jr: true,
    /// };
    /// let midi1_only = Capabilities::builder(Protocols::Midi1).transmit_jr_timestamps(true).build();
    /// let got = wanted.within(midi1_only);
    /// assert_eq!(got.protocol, MaybeReserved::Value(Protocol::Midi1));
    /// assert_eq!((got.rx_jr, got.tx_jr), (false, true));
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

/// Which Function Block a discovery asks about: one, or all.
///
/// A Function Block is one part of a device (M2-104 section 7.1.7). A number above 31 other than
/// `0xFF` is read as a [`MaybeReserved::Reserved`].
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::BlockSelect;
///
/// assert_eq!(BlockSelect::try_from(0xFF), Ok(BlockSelect::All));
/// assert_eq!(u8::from(BlockSelect::All), 0xFF);
/// assert!(BlockSelect::try_from(32).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BlockSelect {
    /// The block with this number.
    One(function_block::Number),
    /// Every block (`0xFF`).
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

/// Which answers a Function Block Discovery asks for (M2-104 section 7.1.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BlockFilter {
    /// Ask for what the block does and which Groups it uses.
    pub info: bool,
    /// Ask for its name.
    pub name: bool,
}

impl BlockFilter {
    /// Asks for both answers: the `i` and `n` bits of the Filter bitmap (section 7.1.7).
    pub const ALL: Self = Self {
        info: true,
        name: true,
    };
}

/// The question that starts it all: what are you, and what can you do?
///
/// M2-104 section 7.1.1 (Endpoint Discovery).
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::{DiscoveryFilter, EndpointDiscovery, Stream, UmpVersion};
/// use tutti_ump::{Message, Ump};
///
/// let ask = Stream::EndpointDiscovery(EndpointDiscovery {
///     version: UmpVersion::V1_1,
///     filter: DiscoveryFilter::ALL,
/// });
/// assert_eq!(Ump::from(ask).decode(), Ok(Message::Stream(ask)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EndpointDiscovery {
    /// The sender's UMP version.
    pub version: UmpVersion,
    /// What it asks for.
    pub filter: DiscoveryFilter,
}

/// The question about a device's Function Blocks (M2-104 section 7.1.7).
///
/// # Examples
///
/// ```
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_ump::stream::{BlockFilter, BlockSelect, FunctionBlockDiscovery, Stream};
/// use tutti_ump::{Message, Ump};
///
/// let ask = Stream::FunctionBlockDiscovery(FunctionBlockDiscovery {
///     block: MaybeReserved::Value(BlockSelect::All),
///     filter: BlockFilter::ALL,
/// });
/// assert_eq!(Ump::from(ask).decode(), Ok(Message::Stream(ask)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FunctionBlockDiscovery {
    /// The block asked about.
    pub block: MaybeReserved<BlockSelect>,
    /// What it asks for.
    pub filter: BlockFilter,
}

/// One packet of an Endpoint Name or a Product Instance Id: 14 bytes, padded with zeros.
///
/// A name longer than one packet is cut by [`text_packets`](crate::stream::text_packets) and
/// joined by [`TextAssembler`](crate::stream::TextAssembler) (M2-104 sections 7.1.4 and 7.1.5).
///
/// # Examples
///
/// ```
/// use tutti_ump::Form;
/// use tutti_ump::stream::{Packet, text_packets};
///
/// let (form, bytes) = text_packets::<14>(b"Piano").next().unwrap();
/// let packet = Packet { form, bytes };
/// assert_eq!(packet.form, Form::Complete);
/// assert_eq!(&packet.bytes[..6], b"Piano\0");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Packet {
    /// The packet's place in the message.
    pub form: Form,
    /// The bytes.
    pub bytes: [u8; 14],
}

/// One packet of a Function Block Name: 13 UTF-8 bytes, padded with zeros.
///
/// It also says which block it names (M2-104 section 7.1.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FunctionBlockNamePacket {
    /// Which block.
    pub block: MaybeReserved<function_block::Number>,
    /// The packet's place in the message.
    pub form: Form,
    /// The bytes.
    pub bytes: [u8; 13],
}

/// A UMP Stream message: one question or answer between two Endpoints.
///
/// These messages are about the whole Endpoint, so they belong to no Group (one of the 16
/// separate streams notes travel on).
///
/// M2-104 section 7.1.
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::Stream;
/// use tutti_ump::{Message, Ump};
///
/// let packet = Ump::from(Stream::StartOfClip);
/// assert_eq!(packet.decode(), Ok(Message::Stream(Stream::StartOfClip)));
/// assert_eq!(packet.group(), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Stream {
    /// Asks an Endpoint to describe itself.
    EndpointDiscovery(EndpointDiscovery),
    /// Its version, Protocols and number of Function Blocks.
    EndpointInfo(EndpointInfo),
    /// Who made the device, and which model it is.
    DeviceIdentity(IdentityReply),
    /// A piece of its name: 14 UTF-8 bytes, padded with zeros.
    EndpointName(Packet),
    /// A piece of its Product Instance Id: 14 ASCII bytes, padded with zeros.
    ProductInstanceId(Packet),
    /// Asks to use a Protocol.
    ConfigurationRequest(stream::Configuration),
    /// Says which Protocol is in use.
    ConfigurationNotification(stream::Configuration),
    /// Asks about Function Blocks.
    FunctionBlockDiscovery(FunctionBlockDiscovery),
    /// What one Function Block does.
    FunctionBlockInfo(function_block::Info),
    /// A piece of a Function Block's name.
    FunctionBlockName(FunctionBlockNamePacket),
    /// Start of Clip: marks where a stored sequence of messages begins to play.
    StartOfClip,
    /// End of Clip: marks where it ends.
    EndOfClip,
}
