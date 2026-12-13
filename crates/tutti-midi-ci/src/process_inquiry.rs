//! The Process Inquiry messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use crate::{DataControl, Muid, ProcessFeatures, ReportScope, header::Header};
use tutti_ump::function_block::MidiCiVersion;

/// An Inquiry: Process Inquiry Capabilities message, which asks which Process Inquiry
/// features a device supports (M2-101 §9.2). It goes to one device, on the Function Block
/// (Device ID `0x7F`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesInquiry {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`).
    pub header: Header,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
}

/// A Reply to Process Inquiry Capabilities, which lists the features the sender supports
/// (M2-101 §9.3). It is sent on the Function Block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesReply {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`).
    pub header: Header,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
    /// The features supported.
    pub features: ProcessFeatures,
}

/// An Inquiry: MIDI Message Report message, which asks a device to report the state of its
/// parameters as MIDI messages (M2-101 §9.5). Its Device ID is the address of the scope.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageReportInquiry {
    /// The Message Format Version of the message.
    pub ci_version: MidiCiVersion,
    /// The MUID of the sending device.
    pub source: Muid,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
    /// How much to report.
    pub control: DataControl,
    /// The address to report on, and which kinds of message to report.
    pub scope: ReportScope,
}

/// A Reply to MIDI Message Report, which begins the report and declares the kinds of message
/// the Responder is about to send (M2-101 §9.6). Its Device ID is the address of the scope,
/// which is the Inquiry's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageReportReply {
    /// The Message Format Version of the message.
    pub ci_version: MidiCiVersion,
    /// The MUID of the sending device.
    pub source: Muid,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
    /// What the Responder will report.
    pub scope: ReportScope,
}

/// An End of MIDI Message Report message, which says the report is complete (M2-101 §9.8).
/// Its Device ID is the Inquiry's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageReportEnd {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
}

impl MessageReportInquiry {
    /// The header of the message. Its Device ID is the address of `scope`.
    #[must_use]
    pub const fn header(&self) -> Header {
        Header {
            device_id: self.scope.address(),
            ci_version: self.ci_version,
            source: self.source,
        }
    }
}

impl MessageReportReply {
    /// The header of the message. Its Device ID is the address of `scope`.
    #[must_use]
    pub const fn header(&self) -> Header {
        Header {
            device_id: self.scope.address(),
            ci_version: self.ci_version,
            source: self.source,
        }
    }
}

/// A message of this category: one variant for each row of its table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Message {
    /// An Inquiry: Process Inquiry Capabilities message.
    CapabilitiesInquiry(CapabilitiesInquiry),
    /// A Reply to Process Inquiry Capabilities.
    CapabilitiesReply(CapabilitiesReply),
    /// An Inquiry: MIDI Message Report message.
    MessageReportInquiry(MessageReportInquiry),
    /// A Reply to MIDI Message Report.
    MessageReportReply(MessageReportReply),
    /// An End of MIDI Message Report message.
    MessageReportEnd(MessageReportEnd),
}

impl From<CapabilitiesInquiry> for Message {
    fn from(message: CapabilitiesInquiry) -> Self {
        Self::CapabilitiesInquiry(message)
    }
}

impl From<CapabilitiesReply> for Message {
    fn from(message: CapabilitiesReply) -> Self {
        Self::CapabilitiesReply(message)
    }
}

impl From<MessageReportInquiry> for Message {
    fn from(message: MessageReportInquiry) -> Self {
        Self::MessageReportInquiry(message)
    }
}

impl From<MessageReportReply> for Message {
    fn from(message: MessageReportReply) -> Self {
        Self::MessageReportReply(message)
    }
}

impl From<MessageReportEnd> for Message {
    fn from(message: MessageReportEnd) -> Self {
        Self::MessageReportEnd(message)
    }
}
