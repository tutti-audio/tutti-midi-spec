//! The Management messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use crate::discovery::{DiscoveryData, ReplyData};
use crate::header::{Header, Muid};
use crate::{ack, nak};
use tutti_midi1::U7;

pub mod endpoint;
mod inquiry;
mod status;
mod text;

pub use inquiry::InquiryError;
pub(crate) use status::sealed;
pub use status::{StatusCode, StatusDetails, StatusMessage};
pub use text::MessageText;

/// Discovery, the opening handshake advertising identity and capabilities
/// (M2-101 §5.5). Always to the Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Discovery {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`), and the Message Format Version says whether the body has the Output Path ID.
    pub header: Header,
    /// Advertised identity and capabilities, and the initiator's Output Path ID.
    pub data: DiscoveryData,
}

impl Discovery {
    /// The Sub-ID#2 of the Discovery message, `0x70` (M2-101 §5.5).
    pub const SUB_ID_2: U7 = U7::new(0x70).unwrap();
}

/// Reply to Discovery (M2-101 §5.6): the same device body, to the initiator.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReplyToDiscovery {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Message Format Version says whether the body has the Version 2 fields.
    pub header: Header,
    /// The initiator, whose MUID the Discovery came from.
    pub destination: Muid,
    /// Advertised identity and capabilities, the echoed Output Path ID and
    /// the Function Block.
    pub data: ReplyData,
}

impl ReplyToDiscovery {
    /// The Sub-ID#2 of the Reply to Discovery message, `0x71` (M2-101 §5.6).
    pub const SUB_ID_2: U7 = U7::new(0x71).unwrap();
}

/// Invalidate MUID: tells a device its MUID collided and it must pick a new
/// one (M2-101 §5.9). Always to the Broadcast MUID. Carries the target MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InvalidateMuid {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The MUID being invalidated: the colliding one, not the sender's.
    pub target: Muid,
}

impl InvalidateMuid {
    /// The Sub-ID#2 of the Invalidate MUID message, `0x7E` (M2-101 §5.9).
    pub const SUB_ID_2: U7 = U7::new(0x7E).unwrap();
}

/// Inquiry: Endpoint (M2-101 §5.7): asks the UMP Endpoint behind a Function
/// Block for one piece of information. To one device, never broadcast.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EndpointInquiry {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
    /// What is asked.
    pub status: endpoint::Status,
}

impl EndpointInquiry {
    /// The Sub-ID#2 of the Inquiry: Endpoint message, `0x72` (M2-101 §5.7).
    pub const SUB_ID_2: U7 = U7::new(0x72).unwrap();
}

/// Reply to Endpoint (M2-101 §5.8): the Status and the data it names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReplyToEndpointInformation {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
    /// The answer.
    pub information_data: endpoint::Information,
}

impl ReplyToEndpointInformation {
    /// The Sub-ID#2 of the Reply to Endpoint Information message, `0x73` (M2-101 §5.8).
    pub const SUB_ID_2: U7 = U7::new(0x73).unwrap();
}

/// ACK: a positive answer or a notice of activity under way (M2-101 §5.10).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ack {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The MUID of the receiving device, the one being answered.
    pub destination: Muid,
    /// What it says.
    pub ack: StatusMessage<ack::Status>,
}

impl Ack {
    /// The Sub-ID#2 of the MIDI-CI ACK message, `0x7D` (M2-101 §5.10).
    pub const SUB_ID_2: U7 = U7::new(0x7D).unwrap();
}

/// NAK: a device rejects a CI message it cannot handle (M2-101 §5.11).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Nak {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The MUID of the receiving device, the one being answered.
    pub destination: Muid,
    /// Which message was rejected, and why.
    pub nak: StatusMessage<nak::Status>,
}

impl Nak {
    /// The Sub-ID#2 of the MIDI-CI NAK message, `0x7F` (M2-101 §5.11).
    pub const SUB_ID_2: U7 = U7::new(0x7F).unwrap();
}

/// A message of this category: one variant for each row of its table.
///
/// See M2-101 §5 (Discovery, Endpoint Information, Invalidate MUID, ACK and NAK).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Discovery, the opening handshake advertising identity and capabilities
    /// (M2-101 §5.5). Always to the Broadcast MUID.
    Discovery(Discovery),
    /// Reply to Discovery (M2-101 §5.6): the same device body, to the initiator.
    ReplyToDiscovery(ReplyToDiscovery),
    /// Invalidate MUID: tells a device its MUID collided and it must pick a new
    /// one (M2-101 §5.9). Always to the Broadcast MUID. Carries the target MUID.
    InvalidateMuid(InvalidateMuid),
    /// Inquiry: Endpoint (M2-101 §5.7): asks the UMP Endpoint behind a Function
    /// Block for one piece of information. To one device, never broadcast.
    EndpointInquiry(EndpointInquiry),
    /// Reply to Endpoint (M2-101 §5.8): the Status and the data it names.
    ReplyToEndpointInformation(ReplyToEndpointInformation),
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

impl From<ReplyToDiscovery> for Message {
    fn from(message: ReplyToDiscovery) -> Self {
        Self::ReplyToDiscovery(message)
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

impl From<ReplyToEndpointInformation> for Message {
    fn from(message: ReplyToEndpointInformation) -> Self {
        Self::ReplyToEndpointInformation(message)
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
