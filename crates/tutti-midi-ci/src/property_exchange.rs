//! The Property Exchange messages (M2-101 Table 11): one struct for each row of its table, and the
//! [`Message`] that holds them. The Header Data and the Property Data are bytes in a [`Chunk`];
//! what they say is M2-103's, in `tutti-midi-ci-pe`.

use tutti_midi_derive::TextEnum;
use tutti_midi1::U7;

use crate::header::{Header, Muid};

mod capabilities;
mod chunk;
mod flow;
mod request_ids;

pub use capabilities::{Capabilities, SimultaneousRequests, Version};
pub use chunk::{
    Chunk, ChunkError, ChunkNumber, ChunkNumberError, MAX_HEADER_DATA_LEN, MAX_PROPERTY_DATA_LEN,
    MESSAGE_OVERHEAD, NumberOfThisChunk, RequestId,
};
pub use flow::{MessageKind, Transaction};
pub use request_ids::RequestIds;

/// One of the two devices of a Property Exchange transaction: the Initiator asks, the Responder
/// answers. It names who ends a Subscription (`endedBy`, M2-103 §11.1, Table 39) and who a Terminate
/// NAK says ends a transaction (M2-103 §12.1: status data 0 is the Responder, 1 the Initiator).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum Role {
    /// The Initiator.
    #[text("initiator")]
    Initiator,
    /// The Responder.
    #[text("responder")]
    Responder,
}

/// An Inquiry: Property Exchange Capabilities message, which tells a peer what Property
/// Exchange features the sender supports (sub-ID#2 `0x30`, M2-101 §8.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesInquiry {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The MUID of the receiving device.
    pub destination: Muid,
    /// What the sender supports.
    pub capabilities: Capabilities,
}

impl CapabilitiesInquiry {
    /// The Sub-ID#2 of the Inquiry: Property Exchange Capabilities message, `0x30` (M2-101 §8.5).
    pub const SUB_ID_2: U7 = U7::new(0x30).unwrap();
}

/// A Reply to Property Exchange Capabilities, which tells the asker what the sender
/// supports (sub-ID#2 `0x31`, M2-101 §8.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesReply {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The MUID of the receiving device.
    pub destination: Muid,
    /// What the sender supports.
    pub capabilities: Capabilities,
}

impl CapabilitiesReply {
    /// The Sub-ID#2 of the Reply to Property Exchange Capabilities message, `0x31` (M2-101 §8.6).
    pub const SUB_ID_2: U7 = U7::new(0x31).unwrap();
}

/// A Get Property Data inquiry, which asks for the value of a property (sub-ID#2 `0x34`,
/// M2-101 §8). Carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GetPropertyDataInquiry {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The MUID of the receiving device.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// A Reply to Get Property Data, which carries the value asked for (sub-ID#2 `0x35`,
/// M2-101 §8). Carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GetPropertyDataReply {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The MUID of the receiving device.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// A Set Property Data inquiry, which asks the receiver to change a property (sub-ID#2
/// `0x36`, M2-101 §8). Carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetPropertyDataInquiry {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The MUID of the receiving device.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// A Reply to Set Property Data, which says whether the change was made (sub-ID#2 `0x37`,
/// M2-101 §8). Carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetPropertyDataReply {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The MUID of the receiving device.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// A Subscription inquiry, which asks to be told when a property changes, or to stop
/// (sub-ID#2 `0x38`, M2-101 §8). Carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Subscription {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The MUID of the receiving device.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// A Reply to Subscription (sub-ID#2 `0x39`, M2-101 §8). Carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SubscriptionReply {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The MUID of the receiving device.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// A Notify message, which reports the status of a transaction by its Request ID, in the
/// fields of a chunk (sub-ID#2 `0x3F`, M2-101 §8.13, Table 39). A device should not send one; one received is read as M2-103 §12
/// says, with its status in the Header Data.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Notify {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The MUID of the receiving device.
    pub destination: Muid,
    /// The chunk that carries the status.
    pub chunk: Chunk,
}

impl Notify {
    /// The Sub-ID#2 of the Notify message, `0x3F` (M2-101 §8.13).
    pub const SUB_ID_2: U7 = U7::new(0x3F).unwrap();
}

/// A Property Exchange message (M2-101 Table 4, §8): the two Capabilities messages, the six
/// that carry a chunk (the Get, Set and Subscription transactions' Inquiries and Replies), and
/// Notify.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// An Inquiry: Property Exchange Capabilities.
    CapabilitiesInquiry(CapabilitiesInquiry),
    /// A Reply to Property Exchange Capabilities.
    CapabilitiesReply(CapabilitiesReply),
    /// An Inquiry: Get Property Data.
    GetPropertyDataInquiry(GetPropertyDataInquiry),
    /// A Reply to Get Property Data.
    GetPropertyDataReply(GetPropertyDataReply),
    /// An Inquiry: Set Property Data.
    SetPropertyDataInquiry(SetPropertyDataInquiry),
    /// A Reply to Set Property Data.
    SetPropertyDataReply(SetPropertyDataReply),
    /// A Subscription.
    Subscription(Subscription),
    /// A Reply to Subscription.
    SubscriptionReply(SubscriptionReply),
    /// A Notify message.
    Notify(Notify),
}

impl Message {
    /// Creates the Get, Set or Subscription message of `kind` from `header`, `destination` and
    /// `chunk`.
    #[must_use]
    pub fn from_kind(kind: MessageKind, header: Header, destination: Muid, chunk: Chunk) -> Self {
        match kind {
            MessageKind::GET_INQUIRY => Self::GetPropertyDataInquiry(GetPropertyDataInquiry {
                header,
                destination,
                chunk,
            }),
            MessageKind::GET_REPLY => Self::GetPropertyDataReply(GetPropertyDataReply {
                header,
                destination,
                chunk,
            }),
            MessageKind::SET_INQUIRY => Self::SetPropertyDataInquiry(SetPropertyDataInquiry {
                header,
                destination,
                chunk,
            }),
            MessageKind::SET_REPLY => Self::SetPropertyDataReply(SetPropertyDataReply {
                header,
                destination,
                chunk,
            }),
            MessageKind::SUBSCRIPTION_INQUIRY => Self::Subscription(Subscription {
                header,
                destination,
                chunk,
            }),
            MessageKind::SUBSCRIPTION_REPLY => Self::SubscriptionReply(SubscriptionReply {
                header,
                destination,
                chunk,
            }),
        }
    }

    /// The sender, Device ID and Message Format Version of the message.
    #[must_use]
    pub fn header(&self) -> Header {
        match self {
            Self::CapabilitiesInquiry(m) => m.header,
            Self::CapabilitiesReply(m) => m.header,
            Self::GetPropertyDataInquiry(m) => m.header,
            Self::GetPropertyDataReply(m) => m.header,
            Self::SetPropertyDataInquiry(m) => m.header,
            Self::SetPropertyDataReply(m) => m.header,
            Self::Subscription(m) => m.header,
            Self::SubscriptionReply(m) => m.header,
            Self::Notify(m) => m.header,
        }
    }

    /// The Destination MUID.
    #[must_use]
    pub fn destination(&self) -> Muid {
        match self {
            Self::CapabilitiesInquiry(m) => m.destination,
            Self::CapabilitiesReply(m) => m.destination,
            Self::GetPropertyDataInquiry(m) => m.destination,
            Self::GetPropertyDataReply(m) => m.destination,
            Self::SetPropertyDataInquiry(m) => m.destination,
            Self::SetPropertyDataReply(m) => m.destination,
            Self::Subscription(m) => m.destination,
            Self::SubscriptionReply(m) => m.destination,
            Self::Notify(m) => m.destination,
        }
    }

    /// Which of the six messages that carry a chunk this is, or `None` for the Capabilities
    /// messages and Notify.
    #[must_use]
    pub const fn kind(&self) -> Option<MessageKind> {
        match self {
            Self::GetPropertyDataInquiry(_) => Some(MessageKind::GET_INQUIRY),
            Self::GetPropertyDataReply(_) => Some(MessageKind::GET_REPLY),
            Self::SetPropertyDataInquiry(_) => Some(MessageKind::SET_INQUIRY),
            Self::SetPropertyDataReply(_) => Some(MessageKind::SET_REPLY),
            Self::Subscription(_) => Some(MessageKind::SUBSCRIPTION_INQUIRY),
            Self::SubscriptionReply(_) => Some(MessageKind::SUBSCRIPTION_REPLY),
            Self::CapabilitiesInquiry(_) | Self::CapabilitiesReply(_) | Self::Notify(_) => None,
        }
    }

    /// The chunk of one of the six messages that carry a chunk, or `None` for the Capabilities
    /// messages and Notify.
    #[must_use]
    pub fn chunk(&self) -> Option<&Chunk> {
        match self {
            Self::GetPropertyDataInquiry(m) => Some(&m.chunk),
            Self::GetPropertyDataReply(m) => Some(&m.chunk),
            Self::SetPropertyDataInquiry(m) => Some(&m.chunk),
            Self::SetPropertyDataReply(m) => Some(&m.chunk),
            Self::Subscription(m) => Some(&m.chunk),
            Self::SubscriptionReply(m) => Some(&m.chunk),
            Self::CapabilitiesInquiry(_) | Self::CapabilitiesReply(_) | Self::Notify(_) => None,
        }
    }

    /// The message's Sub-ID#2.
    #[must_use]
    pub const fn sub_id2(&self) -> U7 {
        match self {
            Self::CapabilitiesInquiry(_) => CapabilitiesInquiry::SUB_ID_2,
            Self::CapabilitiesReply(_) => CapabilitiesReply::SUB_ID_2,
            Self::Notify(_) => Notify::SUB_ID_2,
            Self::GetPropertyDataInquiry(_) => MessageKind::GET_INQUIRY.sub_id2(),
            Self::GetPropertyDataReply(_) => MessageKind::GET_REPLY.sub_id2(),
            Self::SetPropertyDataInquiry(_) => MessageKind::SET_INQUIRY.sub_id2(),
            Self::SetPropertyDataReply(_) => MessageKind::SET_REPLY.sub_id2(),
            Self::Subscription(_) => MessageKind::SUBSCRIPTION_INQUIRY.sub_id2(),
            Self::SubscriptionReply(_) => MessageKind::SUBSCRIPTION_REPLY.sub_id2(),
        }
    }

    pub(crate) fn is_sub_id2(sub_id2: U7) -> bool {
        matches!(sub_id2.get(), 0x30 | 0x31 | 0x34..=0x39 | 0x3F)
    }

    pub(crate) fn encode_body(&self, out: &mut impl Extend<u8>) {
        match self {
            Self::CapabilitiesInquiry(m) => m.capabilities.encode_body(out),
            Self::CapabilitiesReply(m) => m.capabilities.encode_body(out),
            Self::Notify(m) => out.extend(m.chunk.encode_fields()),
            Self::GetPropertyDataInquiry(m) => out.extend(m.chunk.encode_fields()),
            Self::GetPropertyDataReply(m) => out.extend(m.chunk.encode_fields()),
            Self::SetPropertyDataInquiry(m) => out.extend(m.chunk.encode_fields()),
            Self::SetPropertyDataReply(m) => out.extend(m.chunk.encode_fields()),
            Self::Subscription(m) => out.extend(m.chunk.encode_fields()),
            Self::SubscriptionReply(m) => out.extend(m.chunk.encode_fields()),
        }
    }

    pub(crate) fn decode(
        header: Header,
        destination: Muid,
        sub_id2: U7,
        body: &[u8],
    ) -> Option<Self> {
        match sub_id2 {
            CapabilitiesInquiry::SUB_ID_2 => Capabilities::decode_body(body).map(|capabilities| {
                Self::CapabilitiesInquiry(CapabilitiesInquiry {
                    header,
                    destination,
                    capabilities,
                })
            }),
            CapabilitiesReply::SUB_ID_2 => Capabilities::decode_body(body).map(|capabilities| {
                Self::CapabilitiesReply(CapabilitiesReply {
                    header,
                    destination,
                    capabilities,
                })
            }),
            Notify::SUB_ID_2 => Chunk::try_from(body).ok().map(|chunk| {
                Self::Notify(Notify {
                    header,
                    destination,
                    chunk,
                })
            }),
            _ => Some(Self::from_kind(
                MessageKind::from_sub_id2(sub_id2)?,
                header,
                destination,
                Chunk::try_from(body).ok()?,
            )),
        }
    }
}
