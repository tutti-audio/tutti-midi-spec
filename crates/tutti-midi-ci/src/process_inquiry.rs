//! The Process Inquiry messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use crate::{DataControl, Muid, ProcessFeatures, ReportScope, header::Header};
use tutti_ump::function_block::CiVersion;

/// Inquiry: Process Inquiry Capabilities (§9.2): asks which Process Inquiry
/// features a device supports. To one device, on the Function Block: its Device
/// ID is `0x7F`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesInquiry {
    /// Addressing preamble: its Device ID is the Function Block's.
    pub header: Header,
    /// The device asked.
    pub destination: Muid,
}

/// Reply to Process Inquiry Capabilities (§9.3), on the Function Block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesReply {
    /// Addressing preamble: its Device ID is the Function Block's.
    pub header: Header,
    /// The device that asked.
    pub destination: Muid,
    /// The features supported.
    pub features: ProcessFeatures,
}

/// Inquiry: MIDI Message Report (§9.5): asks a device to report the state of
/// its parameters as MIDI messages. Its Device ID is the scope's address.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageReportInquiry {
    /// CI message version of the preamble.
    pub ci_version: CiVersion,
    /// MUID of the sender.
    pub source: Muid,
    /// The device asked.
    pub destination: Muid,
    /// How much to report.
    pub control: DataControl,
    /// Where, and which kinds of message.
    pub scope: ReportScope,
}

/// Reply to MIDI Message Report (§9.6): begins the report, declaring the kinds
/// of message the Responder is about to send. Its Device ID is the scope's
/// address, which is the Inquiry's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageReportReply {
    /// CI message version of the preamble.
    pub ci_version: CiVersion,
    /// MUID of the sender.
    pub source: Muid,
    /// The device that asked.
    pub destination: Muid,
    /// What the Responder will report.
    pub scope: ReportScope,
}

/// End of MIDI Message Report (§9.8): the report is complete. Its Device ID, in
/// the header, is the Inquiry's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageReportEnd {
    /// Addressing preamble.
    pub header: Header,
    /// The device that asked.
    pub destination: Muid,
}

impl MessageReportInquiry {
    /// The preamble: its Device ID is the `scope`'s address, the one home of that fact.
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
    /// The preamble: its Device ID is the `scope`'s address, the one home of that fact.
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
    /// Inquiry: Process Inquiry Capabilities (§9.2): asks which Process Inquiry
    /// features a device supports. To one device, on the Function Block: its Device
    /// ID is `0x7F`.
    CapabilitiesInquiry(CapabilitiesInquiry),
    /// Reply to Process Inquiry Capabilities (§9.3), on the Function Block.
    CapabilitiesReply(CapabilitiesReply),
    /// Inquiry: MIDI Message Report (§9.5): asks a device to report the state of
    /// its parameters as MIDI messages. Its Device ID is the scope's address.
    MessageReportInquiry(MessageReportInquiry),
    /// Reply to MIDI Message Report (§9.6): begins the report, declaring the kinds
    /// of message the Responder is about to send. Its Device ID is the scope's
    /// address, which is the Inquiry's.
    MessageReportReply(MessageReportReply),
    /// End of MIDI Message Report (§9.8): the report is complete. Its Device ID, in
    /// the header, is the Inquiry's.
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
