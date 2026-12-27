//! Process Inquiry: asking a device for its current state, such as which controllers are set.
//!
//! A keyboard connects to a synthesizer that already has knobs turned. It can ask for a *MIDI
//! Message Report*, and the synthesizer sends that state back as ordinary MIDI messages.
//!
//! To ask, use [`Initiator`]. To answer a MIDI Message Report, use `ReportResponder`, with the
//! `receiver` feature. The structs here are the messages of M2-101
//! Table 4, one for each row, and [`Message`] holds any of them.

use crate::header::{Header, Muid};
use tutti_midi1::U7;
use tutti_ump::function_block::MidiCiVersion;

mod initiator;
#[cfg(feature = "receiver")]
mod responder;
mod values;

pub use initiator::{Error, Event, Initiator, ReportEvent, ReportRequest};
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub use responder::{Abort, ReportItem, ReportResponder, ReportSources};
pub use values::{
    ChannelControllerMessages, MessageDataControl, NoteDataMessages, ReportScope,
    SupportedFeatures, SystemMessages,
};

/// "Which parts of Process Inquiry do you support?" (M2-101 §9.2). Goes to one device, on the
/// Function Block (Device ID `0x7F`).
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

/// The answer: the features the sender supports (M2-101 §9.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapabilitiesReply {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the Function Block (`0x7F`).
    pub header: Header,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
    /// What is supported.
    pub supported_features: SupportedFeatures,
}

impl CapabilitiesReply {
    /// The Sub-ID#2 of the Reply to Process Inquiry Capabilities message, `0x41` (M2-101 §9.3).
    pub const SUB_ID_2: U7 = U7::new(0x41).unwrap();
}

/// "Send me your state as MIDI messages" (M2-101 §9.5). Its Device ID is the address asked.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MidiMessageReportInquiry {
    /// The message's Message Format Version.
    pub message_format_version: MidiCiVersion,
    /// The sender.
    pub source: Muid,
    /// The device asked.
    pub destination: Muid,
    /// How much to report.
    pub message_data_control: MessageDataControl,
    /// Which Channels, and which kinds of message.
    pub scope: ReportScope,
}

impl MidiMessageReportInquiry {
    /// The Sub-ID#2 of the Inquiry: MIDI Message Report message, `0x42` (M2-101 §9.5).
    pub const SUB_ID_2: U7 = U7::new(0x42).unwrap();
}

/// "Here comes the report", listing the kinds of message to be sent (M2-101 §9.6). Its Device ID
/// is the Inquiry's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MidiMessageReportReply {
    /// The message's Message Format Version.
    pub message_format_version: MidiCiVersion,
    /// The sender.
    pub source: Muid,
    /// The device that asked.
    pub destination: Muid,
    /// What will be reported.
    pub scope: ReportScope,
}

impl MidiMessageReportReply {
    /// The Sub-ID#2 of the Reply to MIDI Message Report message, `0x43` (M2-101 §9.6).
    pub const SUB_ID_2: U7 = U7::new(0x43).unwrap();
}

/// "The report is complete" (M2-101 §9.8). Its Device ID is the Inquiry's.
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
    /// Returns the header, whose Device ID is the address of the `scope`.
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
    /// Returns the header, whose Device ID is the address of the `scope`.
    #[must_use]
    pub const fn header(&self) -> Header {
        Header {
            device_id: self.scope.device_id(),
            message_format_version: self.message_format_version,
            source: self.source,
        }
    }
}

/// Any Process Inquiry message.
///
/// See M2-101 §9 (Process Inquiry).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::header::Header;
/// use tutti_midi_ci::process_inquiry::{CapabilitiesInquiry, Message};
///
/// let inquiry = CapabilitiesInquiry {
///     header: Header::new(Muid::new(0x42).unwrap()),
///     destination: Muid::new(0x43).unwrap(),
/// };
/// assert_eq!(Message::from(inquiry.clone()), Message::CapabilitiesInquiry(inquiry));
/// ```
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
