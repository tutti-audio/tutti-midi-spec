//! The Property Exchange messages: reading and changing a device's settings (M2-101 Table 11).
//!
//! A keyboard asks a synthesizer "what is your list of sounds?" and gets the answer as JSON text.
//! These messages carry that text in pieces called *chunks*. What the text says is defined in
//! M2-103, and the [`tutti-midi-ci-pe`](https://docs.rs/tutti-midi-ci-pe) crate reads it and runs
//! the conversation.
//!
//! The one asking is the *Initiator*; the one answering is the *Responder*. There is a struct for
//! each message, and [`Message`] holds any of them.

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

/// Which side of an exchange: the Initiator asks, the Responder answers.
///
/// It names who ends a Subscription (`endedBy`, M2-103 §11.1, Table 39) and who a Terminate NAK says
/// ends an exchange (M2-103 §12.1: status data 0 is the Responder, 1 the Initiator).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::property_exchange::Role;
///
/// assert_eq!("initiator".parse::<Role>().ok(), Some(Role::Initiator));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum Role {
    /// The device that asks.
    #[text("initiator")]
    Initiator,
    /// The device that answers.
    #[text("responder")]
    Responder,
}

/// "What Property Exchange do you support? This is what I support." (sub-ID#2 `0x30`, M2-101 §8.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesInquiry {
    /// The sender and version. The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// What the sender supports.
    pub capabilities: Capabilities,
}

impl CapabilitiesInquiry {
    /// The Sub-ID#2 of the Inquiry: Property Exchange Capabilities message, `0x30` (M2-101 §8.5).
    pub const SUB_ID_2: U7 = U7::new(0x30).unwrap();
}

/// The answer to it (sub-ID#2 `0x31`, M2-101 §8.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesReply {
    /// The sender and version. The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// What the sender supports.
    pub capabilities: Capabilities,
}

impl CapabilitiesReply {
    /// The Sub-ID#2 of the Reply to Property Exchange Capabilities message, `0x31` (M2-101 §8.6).
    pub const SUB_ID_2: U7 = U7::new(0x31).unwrap();
}

/// "Send me this setting" (sub-ID#2 `0x34`, M2-101 §8).
///
/// It carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GetPropertyDataInquiry {
    /// The sender and version. The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, chunk numbers, header text and data.
    pub chunk: Chunk,
}

/// The setting asked for (sub-ID#2 `0x35`, M2-101 §8).
///
/// It carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GetPropertyDataReply {
    /// The sender and version. The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, chunk numbers, header text and data.
    pub chunk: Chunk,
}

/// "Change this setting" (sub-ID#2 `0x36`, M2-101 §8).
///
/// It carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetPropertyDataInquiry {
    /// The sender and version. The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, chunk numbers, header text and data.
    pub chunk: Chunk,
}

/// Whether it was changed (sub-ID#2 `0x37`, M2-101 §8).
///
/// It carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetPropertyDataReply {
    /// The sender and version. The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, chunk numbers, header text and data.
    pub chunk: Chunk,
}

/// "Tell me when this changes", or stop (sub-ID#2 `0x38`, M2-101 §8).
///
/// It carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Subscription {
    /// The sender and version. The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, chunk numbers, header text and data.
    pub chunk: Chunk,
}

/// The answer to a Subscription (sub-ID#2 `0x39`, M2-101 §8).
///
/// It carries one chunk of the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SubscriptionReply {
    /// The sender and version. The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk: the Request ID, chunk numbers, header text and data.
    pub chunk: Chunk,
}

/// A status report for a request (sub-ID#2 `0x3F`, M2-101 §8.13, Table 39). A device should not send one. One that arrives is read as M2-103 §12 says.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Notify {
    /// The sender and version. The Device ID is the Function Block (`0x7F`) (M2-101 §8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The chunk that carries the status.
    pub chunk: Chunk,
}

impl Notify {
    /// The Sub-ID#2 of the Notify message, `0x3F` (M2-101 §8.13).
    pub const SUB_ID_2: U7 = U7::new(0x3F).unwrap();
}

/// Any Property Exchange message (M2-101 Table 4, §8).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::header::Header;
/// use tutti_midi_ci::property_exchange::{
///     Chunk, ChunkNumber, Message, MessageKind, NumberOfThisChunk, RequestId,
/// };
///
/// let chunk = Chunk::new(
///     RequestId::new(1).unwrap(),
///     Some(ChunkNumber::FIRST),
///     NumberOfThisChunk::Number(ChunkNumber::FIRST),
///     br#"{"resource":"DeviceInfo"}"#.to_vec(),
///     Vec::new(),
/// )
/// .unwrap();
/// let header = Header::new(Muid::new(0x42).unwrap());
/// let question = Message::from_kind(
///     MessageKind::GET_INQUIRY, header, Muid::new(0x43).unwrap(), chunk,
/// );
/// assert!(matches!(question, Message::GetPropertyDataInquiry(_)));
/// assert_eq!(question.kind(), Some(MessageKind::GET_INQUIRY));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// What do you support?
    CapabilitiesInquiry(CapabilitiesInquiry),
    /// This is what I support.
    CapabilitiesReply(CapabilitiesReply),
    /// Get.
    GetPropertyDataInquiry(GetPropertyDataInquiry),
    /// The answer to a Get.
    GetPropertyDataReply(GetPropertyDataReply),
    /// Set.
    SetPropertyDataInquiry(SetPropertyDataInquiry),
    /// The answer to a Set.
    SetPropertyDataReply(SetPropertyDataReply),
    /// Start or stop a Subscription.
    Subscription(Subscription),
    /// The answer to a Subscription.
    SubscriptionReply(SubscriptionReply),
    /// A status report.
    Notify(Notify),
}

impl Message {
    /// Creates the Get, Set or Subscription message of `kind` from its parts. See the [type page](Message).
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

    /// Returns the sender and version.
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

    /// Returns the device it is for.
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

    /// Returns which of the six chunked messages this is, or `None` for the Capabilities messages and Notify.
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

    /// Returns the chunk of one of the six chunked messages, or `None` for the others.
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

    /// Returns the sub-ID#2.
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
