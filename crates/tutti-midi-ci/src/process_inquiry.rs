//! The Process Inquiry messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use crate::header::{Header, Muid};
use tutti_midi1::U7;
use tutti_ump::function_block::MidiCiVersion;

mod initiator;
mod values;

pub use initiator::{Error, Event, Initiator, ReportEvent, ReportRequest};
pub use values::{
    ChannelControllerMessages, MessageDataControl, NoteDataMessages, ReportScope,
    SupportedFeatures, SystemMessages,
};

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

impl CapabilitiesInquiry {
    /// The Sub-ID#2 of the Inquiry: Process Inquiry Capabilities message, `0x40` (M2-101 §9.2).
    pub const SUB_ID_2: U7 = U7::new(0x40).unwrap();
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
    pub supported_features: SupportedFeatures,
}

impl CapabilitiesReply {
    /// The Sub-ID#2 of the Reply to Process Inquiry Capabilities message, `0x41` (M2-101 §9.3).
    pub const SUB_ID_2: U7 = U7::new(0x41).unwrap();
}

/// An Inquiry: MIDI Message Report message, which asks a device to report the state of its
/// parameters as MIDI messages (M2-101 §9.5). Its Device ID is the address of the scope.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MidiMessageReportInquiry {
    /// The Message Format Version of the message.
    pub message_format_version: MidiCiVersion,
    /// The MUID of the sending device.
    pub source: Muid,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
    /// How much to report.
    pub message_data_control: MessageDataControl,
    /// The address to report on, and which kinds of message to report.
    pub scope: ReportScope,
}

impl MidiMessageReportInquiry {
    /// The Sub-ID#2 of the Inquiry: MIDI Message Report message, `0x42` (M2-101 §9.5).
    pub const SUB_ID_2: U7 = U7::new(0x42).unwrap();
}

/// A Reply to MIDI Message Report, which begins the report and declares the kinds of message
/// the Responder is about to send (M2-101 §9.6). Its Device ID is the address of the scope,
/// which is the Inquiry's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MidiMessageReportReply {
    /// The Message Format Version of the message.
    pub message_format_version: MidiCiVersion,
    /// The MUID of the sending device.
    pub source: Muid,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
    /// What the Responder will report.
    pub scope: ReportScope,
}

impl MidiMessageReportReply {
    /// The Sub-ID#2 of the Reply to MIDI Message Report message, `0x43` (M2-101 §9.6).
    pub const SUB_ID_2: U7 = U7::new(0x43).unwrap();
}

/// An End of MIDI Message Report message, which says the report is complete (M2-101 §9.8).
/// Its Device ID is the Inquiry's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EndOfMidiMessageReport {
    /// The sender, Device ID and Message Format Version of the message.
    pub header: Header,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
}

impl EndOfMidiMessageReport {
    /// The Sub-ID#2 of the End of MIDI Message Report message, `0x44` (M2-101 §9.8).
    pub const SUB_ID_2: U7 = U7::new(0x44).unwrap();
}

impl MidiMessageReportInquiry {
    /// The header of the message. Its Device ID is the address of `scope`.
    #[must_use]
    pub const fn header(&self) -> Header {
        Header {
            device_id: self.scope.device_id(),
            message_format_version: self.message_format_version,
            source: self.source,
        }
    }
}

impl MidiMessageReportReply {
    /// The header of the message. Its Device ID is the address of `scope`.
    #[must_use]
    pub const fn header(&self) -> Header {
        Header {
            device_id: self.scope.device_id(),
            message_format_version: self.message_format_version,
            source: self.source,
        }
    }
}

/// A message of this category: one variant for each row of its table.
///
/// See M2-101 §9 (Process Inquiry).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// An Inquiry: Process Inquiry Capabilities message.
    CapabilitiesInquiry(CapabilitiesInquiry),
    /// A Reply to Process Inquiry Capabilities.
    CapabilitiesReply(CapabilitiesReply),
    /// An Inquiry: MIDI Message Report message.
    MidiMessageReportInquiry(MidiMessageReportInquiry),
    /// A Reply to MIDI Message Report.
    MidiMessageReportReply(MidiMessageReportReply),
    /// An End of MIDI Message Report message.
    EndOfMidiMessageReport(EndOfMidiMessageReport),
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

impl From<MidiMessageReportInquiry> for Message {
    fn from(message: MidiMessageReportInquiry) -> Self {
        Self::MidiMessageReportInquiry(message)
    }
}

impl From<MidiMessageReportReply> for Message {
    fn from(message: MidiMessageReportReply) -> Self {
        Self::MidiMessageReportReply(message)
    }
}

impl From<EndOfMidiMessageReport> for Message {
    fn from(message: EndOfMidiMessageReport) -> Self {
        Self::EndOfMidiMessageReport(message)
    }
}
