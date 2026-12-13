//! The Property Exchange messages (M2-101 Table 11): one struct for each row of its table, and the
//! [`Message`] that holds them. The Header Data and the Property Data are bytes in a [`Chunk`];
//! what they say is M2-103's, in `tutti-midi-ci-pe`.

use tutti_midi_derive::TextEnum;
use tutti_midi1::U7;

use crate::header::Header;
use crate::{
    Muid, SUB_ID2_PE_CAPABILITIES_INQUIRY, SUB_ID2_PE_CAPABILITIES_REPLY, SUB_ID2_PE_NOTIFY,
};

pub use crate::pe::{
    Capabilities, Chunk, ChunkError, MessageKind, RequestId, Transaction, Version,
};

/// One of the two devices of a Property Exchange transaction: the Initiator asks, the Responder
/// answers. It names who ends a Subscription (`endedBy`, M2-103 §11.1, Table 39) and who a Terminate
/// NAK says ends a transaction (M2-103 §12.1: status data 0 is the Responder, 1 the Initiator).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum Party {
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

/// A Get Property Data inquiry, which asks for the value of a property (sub-ID#2 `0x34`,
/// M2-101 §8). Carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GetInquiry {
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
pub struct GetReply {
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
pub struct SetInquiry {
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
pub struct SetReply {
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
pub struct SubscriptionInquiry {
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

/// One of the six rows of Table 11 that carry a chunk of a transaction: the Get, Set and
/// Subscription Inquiries and their Replies.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Chunked {
    /// A Get Property Data inquiry.
    GetInquiry(GetInquiry),
    /// A Reply to Get Property Data.
    GetReply(GetReply),
    /// A Set Property Data inquiry.
    SetInquiry(SetInquiry),
    /// A Reply to Set Property Data.
    SetReply(SetReply),
    /// A Subscription inquiry.
    SubscriptionInquiry(SubscriptionInquiry),
    /// A Reply to Subscription.
    SubscriptionReply(SubscriptionReply),
}

impl Chunked {
    /// Creates the message of `kind` from `header`, `destination` and `chunk`.
    #[must_use]
    pub fn new(kind: MessageKind, header: Header, destination: Muid, chunk: Chunk) -> Self {
        match kind {
            MessageKind::GET_INQUIRY => Self::GetInquiry(GetInquiry {
                header,
                destination,
                chunk,
            }),
            MessageKind::GET_REPLY => Self::GetReply(GetReply {
                header,
                destination,
                chunk,
            }),
            MessageKind::SET_INQUIRY => Self::SetInquiry(SetInquiry {
                header,
                destination,
                chunk,
            }),
            MessageKind::SET_REPLY => Self::SetReply(SetReply {
                header,
                destination,
                chunk,
            }),
            MessageKind::SUBSCRIPTION_INQUIRY => Self::SubscriptionInquiry(SubscriptionInquiry {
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
            Self::GetInquiry(m) => m.header,
            Self::GetReply(m) => m.header,
            Self::SetInquiry(m) => m.header,
            Self::SetReply(m) => m.header,
            Self::SubscriptionInquiry(m) => m.header,
            Self::SubscriptionReply(m) => m.header,
        }
    }

    /// The MUID of the receiving device.
    #[must_use]
    pub fn destination(&self) -> Muid {
        match self {
            Self::GetInquiry(m) => m.destination,
            Self::GetReply(m) => m.destination,
            Self::SetInquiry(m) => m.destination,
            Self::SetReply(m) => m.destination,
            Self::SubscriptionInquiry(m) => m.destination,
            Self::SubscriptionReply(m) => m.destination,
        }
    }

    /// Which of the six Get, Set and Subscription messages this is.
    #[must_use]
    pub const fn kind(&self) -> MessageKind {
        match self {
            Self::GetInquiry(_) => MessageKind::GET_INQUIRY,
            Self::GetReply(_) => MessageKind::GET_REPLY,
            Self::SetInquiry(_) => MessageKind::SET_INQUIRY,
            Self::SetReply(_) => MessageKind::SET_REPLY,
            Self::SubscriptionInquiry(_) => MessageKind::SUBSCRIPTION_INQUIRY,
            Self::SubscriptionReply(_) => MessageKind::SUBSCRIPTION_REPLY,
        }
    }

    /// The chunk of the message that this carries.
    #[must_use]
    pub fn chunk(&self) -> &Chunk {
        match self {
            Self::GetInquiry(m) => &m.chunk,
            Self::GetReply(m) => &m.chunk,
            Self::SetInquiry(m) => &m.chunk,
            Self::SetReply(m) => &m.chunk,
            Self::SubscriptionInquiry(m) => &m.chunk,
            Self::SubscriptionReply(m) => &m.chunk,
        }
    }
}

/// A Property Exchange message (M2-101 Table 11): the two Capabilities rows, the six rows that
/// carry a chunk, and Notify.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// An Inquiry: Property Exchange Capabilities.
    CapabilitiesInquiry(CapabilitiesInquiry),
    /// A Reply to Property Exchange Capabilities.
    CapabilitiesReply(CapabilitiesReply),
    /// One of the six rows that carry a chunk.
    Chunked(Chunked),
    /// A Notify message.
    Notify(Notify),
}

impl From<Chunked> for Message {
    fn from(row: Chunked) -> Self {
        Self::Chunked(row)
    }
}

impl Message {
    /// The sender, Device ID and Message Format Version of the message.
    #[must_use]
    pub fn header(&self) -> Header {
        match self {
            Self::CapabilitiesInquiry(m) => m.header,
            Self::CapabilitiesReply(m) => m.header,
            Self::Chunked(m) => m.header(),
            Self::Notify(m) => m.header,
        }
    }

    /// The MUID of the receiving device.
    #[must_use]
    pub fn destination(&self) -> Muid {
        match self {
            Self::CapabilitiesInquiry(m) => m.destination,
            Self::CapabilitiesReply(m) => m.destination,
            Self::Chunked(m) => m.destination(),
            Self::Notify(m) => m.destination,
        }
    }

    /// The sub-ID#2.
    #[must_use]
    pub const fn sub_id2(&self) -> U7 {
        match self {
            Self::CapabilitiesInquiry(_) => SUB_ID2_PE_CAPABILITIES_INQUIRY,
            Self::CapabilitiesReply(_) => SUB_ID2_PE_CAPABILITIES_REPLY,
            Self::Chunked(m) => m.kind().sub_id2(),
            Self::Notify(_) => SUB_ID2_PE_NOTIFY,
        }
    }

    /// Whether `sub_id2` is a Property Exchange message's: `0x30`, `0x31`, `0x34` to `0x39` or
    /// `0x3F` (M2-101 Appendix E).
    pub(crate) fn is_sub_id2(sub_id2: U7) -> bool {
        matches!(sub_id2.get(), 0x30 | 0x31 | 0x34..=0x39 | 0x3F)
    }

    pub(crate) fn encode_body(&self, out: &mut impl Extend<u8>) {
        match self {
            Self::CapabilitiesInquiry(m) => m.capabilities.encode_body(out),
            Self::CapabilitiesReply(m) => m.capabilities.encode_body(out),
            Self::Chunked(m) => out.extend(m.chunk().encode_fields()),
            Self::Notify(m) => out.extend(m.chunk.encode_fields()),
        }
    }

    /// The message of sub-ID#2 `sub_id2` with body `body`, or `None` when the body is malformed
    /// or the sub-ID#2 is not Property Exchange's.
    pub(crate) fn decode(
        header: Header,
        destination: Muid,
        sub_id2: U7,
        body: &[u8],
    ) -> Option<Self> {
        match sub_id2 {
            SUB_ID2_PE_CAPABILITIES_INQUIRY => {
                Capabilities::decode_body(body).map(|capabilities| {
                    Self::CapabilitiesInquiry(CapabilitiesInquiry {
                        header,
                        destination,
                        capabilities,
                    })
                })
            }
            SUB_ID2_PE_CAPABILITIES_REPLY => Capabilities::decode_body(body).map(|capabilities| {
                Self::CapabilitiesReply(CapabilitiesReply {
                    header,
                    destination,
                    capabilities,
                })
            }),
            SUB_ID2_PE_NOTIFY => Chunk::try_from(body).ok().map(|chunk| {
                Self::Notify(Notify {
                    header,
                    destination,
                    chunk,
                })
            }),
            _ => Some(Self::Chunked(Chunked::new(
                MessageKind::from_sub_id2(sub_id2)?,
                header,
                destination,
                Chunk::try_from(body).ok()?,
            ))),
        }
    }
}
