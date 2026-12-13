//! The Management messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use crate::{
    AckStatus, CiDeviceId, CiHeader, DiscoveryData, EndpointInfo, EndpointStatus, Muid, NakStatus,
    ReplyData, StatusMessage,
};

/// Discovery, the opening handshake advertising identity and capabilities
/// (M2-101 §5.5). Always to the Broadcast MUID. Its Message Format Version is
/// the one its `data` has ([`DiscoveryData::output_path_id`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Discovery {
    /// The Device ID.
    pub device_id: CiDeviceId,
    /// MUID of the sender.
    pub source: Muid,
    /// Advertised identity and capabilities, and the initiator's Output Path ID.
    pub data: DiscoveryData,
}

/// Reply to Discovery (M2-101 §5.6): the same device body, to the initiator.
/// Its Message Format Version is the one its `data` has
/// ([`ReplyData::version_2`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DiscoveryReply {
    /// The Device ID.
    pub device_id: CiDeviceId,
    /// MUID of the sender.
    pub source: Muid,
    /// The initiator, whose MUID the Discovery came from.
    pub destination: Muid,
    /// Advertised identity and capabilities, the echoed Output Path ID and
    /// the Function Block.
    pub data: ReplyData,
}

/// Invalidate MUID: tells a device its MUID collided and it must pick a new
/// one (M2-101 §5.9). Always to the Broadcast MUID. Carries the target MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InvalidateMuid {
    /// Addressing preamble.
    pub header: CiHeader,
    /// The MUID being invalidated: the colliding one, not the sender's.
    pub target: Muid,
}

/// Inquiry: Endpoint (M2-101 §5.7): asks the UMP Endpoint behind a Function
/// Block for one piece of information. To one device, never broadcast.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EndpointInquiry {
    /// Addressing preamble.
    pub header: CiHeader,
    /// The device asked.
    pub destination: Muid,
    /// What is asked.
    pub status: EndpointStatus,
}

/// Reply to Endpoint (M2-101 §5.8): the Status and the data it names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EndpointReply {
    /// Addressing preamble.
    pub header: CiHeader,
    /// The device that asked.
    pub destination: Muid,
    /// The answer.
    pub info: EndpointInfo,
}

/// ACK: a positive answer or a notice of activity under way (M2-101 §5.10).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ack {
    /// Addressing preamble.
    pub header: CiHeader,
    /// The device being answered.
    pub destination: Muid,
    /// What it says.
    pub ack: StatusMessage<AckStatus>,
}

/// NAK: a device rejects a CI message it cannot handle (M2-101 §5.11).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Nak {
    /// Addressing preamble.
    pub header: CiHeader,
    /// The device being answered.
    pub destination: Muid,
    /// Which message was rejected, and why.
    pub nak: StatusMessage<NakStatus>,
}

/// A message of this category: one variant for each row of its table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Message {
    /// Discovery, the opening handshake advertising identity and capabilities
    /// (M2-101 §5.5). Always to the Broadcast MUID. Its Message Format Version is
    /// the one its `data` has ([`DiscoveryData::output_path_id`]).
    Discovery(Discovery),
    /// Reply to Discovery (M2-101 §5.6): the same device body, to the initiator.
    /// Its Message Format Version is the one its `data` has
    /// ([`ReplyData::version_2`]).
    DiscoveryReply(DiscoveryReply),
    /// Invalidate MUID: tells a device its MUID collided and it must pick a new
    /// one (M2-101 §5.9). Always to the Broadcast MUID. Carries the target MUID.
    InvalidateMuid(InvalidateMuid),
    /// Inquiry: Endpoint (M2-101 §5.7): asks the UMP Endpoint behind a Function
    /// Block for one piece of information. To one device, never broadcast.
    EndpointInquiry(EndpointInquiry),
    /// Reply to Endpoint (M2-101 §5.8): the Status and the data it names.
    EndpointReply(EndpointReply),
    /// ACK: a positive answer or a notice of activity under way (M2-101 §5.10).
    Ack(Ack),
    /// NAK: a device rejects a CI message it cannot handle (M2-101 §5.11).
    Nak(Nak),
}

impl From<Discovery> for Message {
    fn from(message: Discovery) -> Self {
        Self::Discovery(message)
    }
}

impl From<DiscoveryReply> for Message {
    fn from(message: DiscoveryReply) -> Self {
        Self::DiscoveryReply(message)
    }
}

impl From<InvalidateMuid> for Message {
    fn from(message: InvalidateMuid) -> Self {
        Self::InvalidateMuid(message)
    }
}

impl From<EndpointInquiry> for Message {
    fn from(message: EndpointInquiry) -> Self {
        Self::EndpointInquiry(message)
    }
}

impl From<EndpointReply> for Message {
    fn from(message: EndpointReply) -> Self {
        Self::EndpointReply(message)
    }
}

impl From<Ack> for Message {
    fn from(message: Ack) -> Self {
        Self::Ack(message)
    }
}

impl From<Nak> for Message {
    fn from(message: Nak) -> Self {
        Self::Nak(message)
    }
}
