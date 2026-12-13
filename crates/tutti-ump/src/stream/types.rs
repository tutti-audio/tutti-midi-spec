//! The UMP Stream messages (M2-104 section 7.1): the Endpoint and Function Block
//! discovery and configuration messages and the values they carry.

use crate::discovery::Capabilities;
use crate::function_block::{self, GroupSpan, Midi1Bandwidth, UiHint};
use crate::stream;
use crate::sysex8;

use crate::{CiVersion, Field, Form, ManufacturerId, MidiGroup, Protocol, Reserved};
use tutti_midi1::U7;

/// A UMP version (Table 5).
///
/// Versions are ordered by major, then minor: a device that receives an
/// Endpoint Discovery compares the version it carries with its own to choose
/// how much of the message it reads (§7.1.1).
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

impl UmpVersion {
    /// UMP 1.1, the version of M2-104 v1.1 (Table 5).
    pub const V1_1: Self = Self { major: 1, minor: 1 };
}

/// Which notifications an Endpoint Discovery asks for (§7.1.1).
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
    /// `s` (§7.1.1: "Each bit set will result in an individual reply").
    pub const ALL: Self = Self {
        endpoint_info: true,
        device_identity: true,
        endpoint_name: true,
        product_instance_id: true,
        stream_configuration: true,
    };
}

/// An Endpoint Info Notification (§7.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EndpointInfo {
    /// The UMP version.
    pub version: UmpVersion,
    /// The Function Blocks never change.
    pub static_function_blocks: bool,
    /// How many Function Blocks: `0..=32` is defined, a `33..=127` read from
    /// the wire is a [`Field::Reserved`].
    pub function_blocks: Field<function_block::Count>,
    /// Supports the MIDI 2.0 Protocol.
    pub midi2: bool,
    /// Supports the MIDI 1.0 Protocol.
    pub midi1: bool,
    /// Receives JR Timestamps.
    pub rx_jr: bool,
    /// Transmits JR Timestamps.
    pub tx_jr: bool,
}

/// A device's identity, as in a Device Inquiry reply (§7.1.3). Every byte is 7-bit.
///
/// The serde form is the plain derive over fields that each refuse what they
/// cannot hold (`ManufacturerId` and `U7` read back through their own checks).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DeviceIdentity {
    /// The manufacturer's SysEx id (on the wire, three bytes: `xx 00 00` or `00 xx yy`).
    pub manufacturer: ManufacturerId,
    /// The family id, LSB first.
    pub family: [U7; 2],
    /// The model id, LSB first.
    pub model: [U7; 2],
    /// The software revision.
    pub revision: SoftwareRevision,
}

/// A Device's Software Revision Level (§7.1.3): four bytes of 7 bits, "typically
/// the version of software or firmware but may also be the version of
/// hardware". The format is the Device's own, so the four bytes are all it
/// has; how a product's version text maps onto them is the caller's.
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_ump::stream::SoftwareRevision;
///
/// let bytes = [1, 2, 3, 0].map(|byte| U7::new(byte).unwrap());
/// assert_eq!(SoftwareRevision::from(bytes).get(), bytes);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "[U7; 4]", into = "[U7; 4]"))]
pub struct SoftwareRevision([U7; 4]);

impl From<[U7; 4]> for SoftwareRevision {
    /// The four bytes as the wire carries them: a revision a peer declares in
    /// its own format.
    fn from(bytes: [U7; 4]) -> Self {
        Self(bytes)
    }
}

impl From<SoftwareRevision> for [U7; 4] {
    fn from(revision: SoftwareRevision) -> Self {
        revision.get()
    }
}

impl SoftwareRevision {
    /// The four bytes.
    #[must_use]
    pub const fn get(self) -> [U7; 4] {
        self.0
    }
}

/// The payload of Stream Configuration Request and Notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Configuration {
    /// The protocol.
    pub protocol: Field<Protocol>,
    /// Receive JR Timestamps.
    pub rx_jr: bool,
    /// Transmit JR Timestamps.
    pub tx_jr: bool,
}

impl stream::Configuration {
    /// The MIDI 1.0 Protocol with no JR Timestamps either way (§7.1.6.2: Protocol `0x01`,
    /// RXJR and TXJR clear).
    pub const MIDI1: Self = Self {
        protocol: Field::Value(Protocol::Midi1),
        rx_jr: false,
        tx_jr: false,
    };

    /// This request reduced to what an Endpoint that declared `capabilities` supports, as a
    /// Sender that read its Endpoint Info asks for only the features it declared
    /// (§7.1.6.1 steps 1 and 2): the requested Protocol when it is supported, else the one
    /// that is (a request for MIDI 1.0 of an Endpoint that only has MIDI 2.0 is MIDI 2.0),
    /// and a JR direction only where the Endpoint supports it. A reserved requested
    /// Protocol is read as no preference, so MIDI 2.0 when supported.
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Protocols};
    /// use tutti_ump::{Field, Protocol};
    ///
    /// let wanted = tutti_ump::stream::Configuration { protocol: Field::Value(Protocol::Midi2), rx_jr: true, tx_jr: true };
    /// let midi1_only = Capabilities::new(Protocols::Midi1).sending_jr(true);
    /// assert_eq!(
    ///     wanted.within(midi1_only),
    ///     tutti_ump::stream::Configuration { protocol: Field::Value(Protocol::Midi1), rx_jr: false, tx_jr: true }
    /// );
    /// ```
    #[must_use]
    pub const fn within(self, capabilities: Capabilities) -> Self {
        let protocols = capabilities.protocols();
        let protocol = match self.protocol {
            Field::Value(Protocol::Midi1) if protocols.contains(Protocol::Midi1) => Protocol::Midi1,
            _ if protocols.contains(Protocol::Midi2) => Protocol::Midi2,
            _ => Protocol::Midi1,
        };
        Self {
            protocol: Field::Value(protocol),
            rx_jr: self.rx_jr && capabilities.receives_jr(),
            tx_jr: self.tx_jr && capabilities.sends_jr(),
        }
    }
}

/// Which Function Block a Discovery asks about (§7.1.7). A number above 31
/// other than `0xFF` is a [`Field::Reserved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BlockSelect {
    /// One block.
    One(function_block::Id),
    /// All of them (`0xFF`).
    All,
}

impl TryFrom<u8> for BlockSelect {
    type Error = Reserved;

    /// The selection a byte names: a block number `0..=31`, or `0xFF` for all;
    /// any other value is the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match (raw, function_block::Id::new(raw)) {
            (0xFF, _) => Ok(Self::All),
            (_, Some(id)) => Ok(Self::One(id)),
            (n, None) => Err(Reserved::wire(n)),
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BlockFilter {
    /// Function Block Info.
    pub info: bool,
    /// Function Block Name.
    pub name: bool,
}

impl BlockFilter {
    /// Both notifications: the `i` and `n` bits of the Filter bitmap set (§7.1.7).
    pub const ALL: Self = Self {
        info: true,
        name: true,
    };
}

/// A Function Block Info Notification (§7.1.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FunctionBlockInfo {
    /// Whether the block is active.
    pub active: bool,
    /// Which block.
    pub id: Field<function_block::Id>,
    /// Its direction.
    pub direction: Field<function_block::Direction>,
    /// Its UI hint.
    pub ui_hint: UiHint,
    /// MIDI 1.0 port status: `None` is `0`, not a MIDI 1.0 port; `0x03` is reserved, as read.
    pub midi1: Option<Field<Midi1Bandwidth>>,
    /// The first Group it spans.
    pub first_group: Field<MidiGroup>,
    /// How many Groups it spans.
    pub groups_spanned: Field<GroupSpan>,
    /// The MIDI-CI message version: `None` is `0`, no MIDI-CI; a value above
    /// `0x1F` is reserved, as read. A reserved `0` writes as `0` and so reads
    /// back as `None`.
    pub midi_ci_version: Option<Field<CiVersion>>,
    /// Simultaneous SysEx 8 streams supported.
    pub max_sysex8_streams: sysex8::StreamCount,
}

/// UMP Stream messages (M2-104 §7.1). They address the endpoint, so they have
/// no Group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Stream {
    /// Endpoint Discovery.
    EndpointDiscovery {
        /// The sender's UMP version.
        version: UmpVersion,
        /// What it asks for.
        filter: DiscoveryFilter,
    },
    /// Endpoint Info Notification.
    EndpointInfo(EndpointInfo),
    /// Device Identity Notification.
    DeviceIdentity(DeviceIdentity),
    /// Endpoint Name Notification: 14 UTF-8 bytes, zero-padded.
    EndpointName(Form, [u8; 14]),
    /// Product Instance Id Notification: 14 ASCII bytes, zero-padded.
    ProductInstanceId(Form, [u8; 14]),
    /// Stream Configuration Request.
    StreamConfigurationRequest(stream::Configuration),
    /// Stream Configuration Notification.
    StreamConfigurationNotification(stream::Configuration),
    /// Function Block Discovery.
    FunctionBlockDiscovery {
        /// The block asked about.
        block: Field<BlockSelect>,
        /// What it asks for.
        filter: BlockFilter,
    },
    /// Function Block Info Notification.
    FunctionBlockInfo(FunctionBlockInfo),
    /// Function Block Name Notification: 13 UTF-8 bytes, zero-padded.
    FunctionBlockName {
        /// Which block.
        block: Field<function_block::Id>,
        /// The packet's place.
        form: Form,
        /// The bytes.
        bytes: [u8; 13],
    },
    /// Start of Clip.
    StartOfClip,
    /// End of Clip.
    EndOfClip,
}
