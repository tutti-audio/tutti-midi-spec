//! The Profile Configuration messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use tutti_midi1::U14;

use crate::header::{Header, Muid};
use crate::seven_bit::SevenBitData;
use tutti_midi1::U7;

pub mod clip_file;
pub mod details;
pub mod id;
pub mod initiator;
pub mod responder;
pub mod rule;
mod values;

use details::InquiryTarget;
pub use values::{Destination, List, ListError, Lists, NumberOfChannels, SpecificData, State};
pub(crate) use values::{encode_counted_body, has_channels};

/// A Profile Inquiry, which asks which Profiles a device supports at the address in the
/// header (M2-101 §7.2). It goes to one device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Inquiry {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address asked.
    pub header: Header,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
}

impl Inquiry {
    /// The Sub-ID#2 of the Profile Inquiry message, `0x20` (M2-101 §7.2).
    pub const SUB_ID_2: U7 = U7::new(0x20).unwrap();
}

/// A Reply to Profile Inquiry, which lists the Profiles enabled and disabled at the address
/// in the header (M2-101 §7.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reply {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address described.
    pub header: Header,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
    /// The two lists.
    pub profiles: Lists,
}

impl Reply {
    /// The Sub-ID#2 of the Reply to Profile Inquiry message, `0x21` (M2-101 §7.3).
    pub const SUB_ID_2: U7 = U7::new(0x21).unwrap();
}

/// A Set Profile On message, which asks a device to enable a Profile at the address in the
/// header (M2-101 §7.8). This is not the same type as [`clip_file::SetProfileOn`], which is the
/// message stored without MUIDs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOn {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the address, and the Message
    /// Format Version decides whether the Channel count is sent.
    pub header: Header,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
    /// The Profile to enable.
    pub profile: id::Id,
    /// The number of Channels the Profile uses. `None` if the sender uses Message Format
    /// Version 1, which has no such field. Use 0 for a Group or Function Block address.
    pub channels: Option<NumberOfChannels>,
}

impl SetProfileOn {
    /// The Sub-ID#2 of the Set Profile On message, `0x22` (M2-101 §7.8).
    pub const SUB_ID_2: U7 = U7::new(0x22).unwrap();
}

/// A Set Profile Off message, which asks a device to disable a Profile at the address in
/// the header (M2-101 §7.9).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOff {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address.
    pub header: Header,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
    /// The Profile to disable.
    pub profile: id::Id,
}

impl SetProfileOff {
    /// The Sub-ID#2 of the Set Profile Off message, `0x23` (M2-101 §7.9).
    pub const SUB_ID_2: U7 = U7::new(0x23).unwrap();
}

/// A Profile Enabled Report, which says a Profile is now enabled (M2-101 §7.10). It is
/// always sent to the Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnabledReport {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the address, and the Message
    /// Format Version decides whether the Channel count is sent.
    pub header: Header,
    /// The Profile.
    pub profile: id::Id,
    /// The number of Channels the Profile is now enabled on. `None` if the sender uses
    /// Message Format Version 1, which has no such field; 0 for a Group or Function Block
    /// address.
    pub channels: Option<NumberOfChannels>,
}

impl EnabledReport {
    /// The Sub-ID#2 of the Profile Enabled Report message, `0x24` (M2-101 §7.10).
    pub const SUB_ID_2: U7 = U7::new(0x24).unwrap();
}

/// A Profile Disabled Report, which says a Profile is now disabled (M2-101 §7.11). It is
/// always sent to the Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DisabledReport {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the address, and the Message
    /// Format Version decides whether the Channel count is sent.
    pub header: Header,
    /// The Profile.
    pub profile: id::Id,
    /// The number of Channels the Profile is now disabled on. `None` if the sender uses
    /// Message Format Version 1, which has no such field; 0 for a Group or Function Block
    /// address.
    pub channels: Option<NumberOfChannels>,
}

impl DisabledReport {
    /// The Sub-ID#2 of the Profile Disabled Report message, `0x25` (M2-101 §7.11).
    pub const SUB_ID_2: U7 = U7::new(0x25).unwrap();
}

/// A Profile Added Report, which says a Profile is newly supported (M2-101 §7.4). It is sent
/// to the Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AddedReport {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address.
    pub header: Header,
    /// The Profile.
    pub profile: id::Id,
}

impl AddedReport {
    /// The Sub-ID#2 of the Profile Added Report message, `0x26` (M2-101 §7.4).
    pub const SUB_ID_2: U7 = U7::new(0x26).unwrap();
}

/// A Profile Removed Report, which says a Profile is no longer supported (M2-101 §7.5). It
/// is sent to the Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RemovedReport {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address.
    pub header: Header,
    /// The Profile.
    pub profile: id::Id,
}

impl RemovedReport {
    /// The Sub-ID#2 of the Profile Removed Report message, `0x27` (M2-101 §7.5).
    pub const SUB_ID_2: U7 = U7::new(0x27).unwrap();
}

/// A Profile Details Inquiry, which asks for one detail of how a device implements a Profile
/// (M2-101 §7.6).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DetailsInquiry {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address.
    pub header: Header,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
    /// The Profile.
    pub profile: id::Id,
    /// The Inquiry Target, which says which detail is asked for.
    pub target: InquiryTarget,
}

impl DetailsInquiry {
    /// The Sub-ID#2 of the Profile Details Inquiry message, `0x28` (M2-101 §7.6).
    pub const SUB_ID_2: U7 = U7::new(0x28).unwrap();
}

/// A Reply to Profile Details Inquiry, which carries the detail asked for (M2-101 §7.7).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DetailsReply {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address.
    pub header: Header,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
    /// The Profile.
    pub profile: id::Id,
    /// The target answered, as it was in the Profile Details Inquiry.
    pub target: InquiryTarget,
    /// The data of that target.
    pub data: SevenBitData<U14>,
}

impl DetailsReply {
    /// The Sub-ID#2 of the Reply to Profile Details Inquiry message, `0x29` (M2-101 §7.7).
    pub const SUB_ID_2: U7 = U7::new(0x29).unwrap();
}

/// A message of this category: one variant for each row of its table.
///
/// See M2-101 §7 (Profile Configuration).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// A Profile Inquiry.
    Inquiry(Inquiry),
    /// A Reply to Profile Inquiry.
    Reply(Reply),
    /// A Set Profile On message.
    SetProfileOn(SetProfileOn),
    /// A Set Profile Off message.
    SetProfileOff(SetProfileOff),
    /// A Profile Enabled Report.
    EnabledReport(EnabledReport),
    /// A Profile Disabled Report.
    DisabledReport(DisabledReport),
    /// A Profile Added Report.
    AddedReport(AddedReport),
    /// A Profile Removed Report.
    RemovedReport(RemovedReport),
    /// A Profile Details Inquiry.
    DetailsInquiry(DetailsInquiry),
    /// A Reply to Profile Details Inquiry.
    DetailsReply(DetailsReply),
    /// A Profile Specific Data message, which carries data a Profile's specification
    /// defines. It goes to one device or, when the Profile says so, to the Broadcast MUID.
    SpecificData(SpecificData),
}

impl From<Inquiry> for Message {
    fn from(message: Inquiry) -> Self {
        Self::Inquiry(message)
    }
}

impl From<Reply> for Message {
    fn from(message: Reply) -> Self {
        Self::Reply(message)
    }
}

impl From<SetProfileOn> for Message {
    fn from(message: SetProfileOn) -> Self {
        Self::SetProfileOn(message)
    }
}

impl From<SetProfileOff> for Message {
    fn from(message: SetProfileOff) -> Self {
        Self::SetProfileOff(message)
    }
}

impl From<EnabledReport> for Message {
    fn from(message: EnabledReport) -> Self {
        Self::EnabledReport(message)
    }
}

impl From<DisabledReport> for Message {
    fn from(message: DisabledReport) -> Self {
        Self::DisabledReport(message)
    }
}

impl From<AddedReport> for Message {
    fn from(message: AddedReport) -> Self {
        Self::AddedReport(message)
    }
}

impl From<RemovedReport> for Message {
    fn from(message: RemovedReport) -> Self {
        Self::RemovedReport(message)
    }
}

impl From<DetailsInquiry> for Message {
    fn from(message: DetailsInquiry) -> Self {
        Self::DetailsInquiry(message)
    }
}

impl From<DetailsReply> for Message {
    fn from(message: DetailsReply) -> Self {
        Self::DetailsReply(message)
    }
}

impl From<SpecificData> for Message {
    fn from(message: SpecificData) -> Self {
        Self::SpecificData(message)
    }
}
