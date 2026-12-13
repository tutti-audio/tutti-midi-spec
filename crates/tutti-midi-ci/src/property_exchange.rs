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

/// Inquiry: Property Exchange Capabilities (M2-101 §8.5), sub-ID#2 `0x30`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesInquiry {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// What the sender supports.
    pub capabilities: Capabilities,
}

/// Reply to Property Exchange Capabilities (M2-101 §8.6), sub-ID#2 `0x31`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesReply {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// What the sender supports.
    pub capabilities: Capabilities,
}

/// Get Property Data Inquiry (M2-101 §8), sub-ID#2 `0x34`: one chunk of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GetInquiry {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// Reply to Get Property Data (M2-101 §8), sub-ID#2 `0x35`: one chunk of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GetReply {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// Set Property Data Inquiry (M2-101 §8), sub-ID#2 `0x36`: one chunk of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetInquiry {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// Reply to Set Property Data (M2-101 §8), sub-ID#2 `0x37`: one chunk of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetReply {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// Subscription Inquiry (M2-101 §8), sub-ID#2 `0x38`: one chunk of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SubscriptionInquiry {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// Reply to Subscription (M2-101 §8), sub-ID#2 `0x39`: one chunk of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SubscriptionReply {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, the chunk numbers, the Header Data and the Property Data.
    pub chunk: Chunk,
}

/// Notify (M2-101 §8.13, Table 39), sub-ID#2 `0x3F`: the status of a transaction, by Request ID,
/// in the fields of a chunk. A device should not send one; one received is read as M2-103 §12
/// says, with its status in the Header Data.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Notify {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk that carries the status.
    pub chunk: Chunk,
}

/// One of the six rows of Table 11 that carry a chunk of a transaction: the Get, Set and
/// Subscription Inquiries and their Replies.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Chunked {
    /// See [`GetInquiry`].
    GetInquiry(GetInquiry),
    /// See [`GetReply`].
    GetReply(GetReply),
    /// See [`SetInquiry`].
    SetInquiry(SetInquiry),
    /// See [`SetReply`].
    SetReply(SetReply),
    /// See [`SubscriptionInquiry`].
    SubscriptionInquiry(SubscriptionInquiry),
    /// See [`SubscriptionReply`].
    SubscriptionReply(SubscriptionReply),
}

impl Chunked {
    /// The row of `kind` holding `chunk`.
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

    /// The addressing preamble.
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

    /// The device the row is for.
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

    /// The kind of the row.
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

    /// The chunk the row carries.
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
    /// See [`CapabilitiesInquiry`].
    CapabilitiesInquiry(CapabilitiesInquiry),
    /// See [`CapabilitiesReply`].
    CapabilitiesReply(CapabilitiesReply),
    /// One of the six rows that carry a chunk.
    Chunked(Chunked),
    /// See [`Notify`].
    Notify(Notify),
}

impl From<Chunked> for Message {
    fn from(row: Chunked) -> Self {
        Self::Chunked(row)
    }
}

impl Message {
    /// The addressing preamble.
    #[must_use]
    pub fn header(&self) -> Header {
        match self {
            Self::CapabilitiesInquiry(m) => m.header,
            Self::CapabilitiesReply(m) => m.header,
            Self::Chunked(m) => m.header(),
            Self::Notify(m) => m.header,
        }
    }

    /// The device the message is for.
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
