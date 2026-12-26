//! The Management messages: finding devices, and saying yes or no (M2-101 Table 4).
//!
//! There is one struct for each kind of message, and [`Message`] holds any of them. A
//! [`Device`](crate::device::Device) sends and reads these for you.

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

/// "Here I am, and this is what I support." Sent to everybody (M2-101 §5.5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Discovery {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the Function
    /// Block (`0x7F`), and the version says whether the body has the Output Path ID.
    pub header: Header,
    /// Who the sender is and what it supports.
    pub data: DiscoveryData,
}

impl Discovery {
    /// The sub-ID#2 of the Discovery message, `0x70` (M2-101 §5.5).
    pub const SUB_ID_2: U7 = U7::new(0x70).unwrap();
}

/// "I am here too." The same facts, sent back to the asker (M2-101 §5.6).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReplyToDiscovery {
    /// The sender, Device ID and Message Format Version of the message. The version says whether the
    /// body has the Version 2 fields.
    pub header: Header,
    /// The device that sent the Discovery.
    pub destination: Muid,
    /// Who the replier is, with the echoed Output Path ID and the Function Block.
    pub data: ReplyData,
}

impl ReplyToDiscovery {
    /// The sub-ID#2 of the Reply to Discovery message, `0x71` (M2-101 §5.6).
    pub const SUB_ID_2: U7 = U7::new(0x71).unwrap();
}

/// "This MUID is in use twice; its owner must pick another." Sent to everybody (M2-101 §5.9).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InvalidateMuid {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The MUID to give up, not the sender's.
    pub target: Muid,
}

impl InvalidateMuid {
    /// The sub-ID#2 of the Invalidate MUID message, `0x7E` (M2-101 §5.9).
    pub const SUB_ID_2: U7 = U7::new(0x7E).unwrap();
}

/// A question to one device about the MIDI 2.0 port (UMP Endpoint) behind it (M2-101 §5.7).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EndpointInquiry {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The device asked.
    pub destination: Muid,
    /// What is asked.
    pub status: endpoint::Status,
}

impl EndpointInquiry {
    /// The sub-ID#2 of the Inquiry: Endpoint message, `0x72` (M2-101 §5.7).
    pub const SUB_ID_2: U7 = U7::new(0x72).unwrap();
}

/// The answer to an [`EndpointInquiry`] (M2-101 §5.8).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReplyToEndpointInformation {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The device that asked.
    pub destination: Muid,
    /// The answer.
    pub information_data: endpoint::Information,
}

impl ReplyToEndpointInformation {
    /// The sub-ID#2 of the Reply to Endpoint Information message, `0x73` (M2-101 §5.8).
    pub const SUB_ID_2: U7 = U7::new(0x73).unwrap();
}

/// "Yes", or "still working, wait a little" (M2-101 §5.10).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ack {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The device answered.
    pub destination: Muid,
    /// What it says.
    pub ack: StatusMessage<ack::Status>,
}

impl Ack {
    /// The sub-ID#2 of the MIDI-CI ACK message, `0x7D` (M2-101 §5.10).
    pub const SUB_ID_2: U7 = U7::new(0x7D).unwrap();
}

/// "No": a device refuses a message it cannot handle (M2-101 §5.11).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Nak {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The device answered.
    pub destination: Muid,
    /// Which message was refused, and why.
    pub nak: StatusMessage<nak::Status>,
}

impl Nak {
    /// The sub-ID#2 of the MIDI-CI NAK message, `0x7F` (M2-101 §5.11).
    pub const SUB_ID_2: U7 = U7::new(0x7F).unwrap();
}

/// Any Management message.
///
/// Each struct converts into it with `into()`.
///
/// See M2-101 §5 (Discovery, Endpoint Information, Invalidate MUID, ACK and NAK).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::header::Header;
/// use tutti_midi_ci::management::{InvalidateMuid, Message};
///
/// let me = Muid::new(0x42).unwrap();
/// let gone = InvalidateMuid { header: Header::new(me), target: me };
/// assert!(matches!(Message::from(gone), Message::InvalidateMuid(_)));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// A device announcing itself.
    Discovery(Discovery),
    /// The answer to it.
    ReplyToDiscovery(ReplyToDiscovery),
    /// A MUID in use twice.
    InvalidateMuid(InvalidateMuid),
    /// A question about the UMP Endpoint.
    EndpointInquiry(EndpointInquiry),
    /// The answer to it.
    ReplyToEndpointInformation(ReplyToEndpointInformation),
    /// Yes, or wait.
    Ack(Ack),
    /// No.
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
