//! The Profile Configuration messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use tutti_midi1::U14;

use crate::{
    InquiryTarget, Muid, ProfileId, SevenBitData,
    header::Header,
    profile::{self, Lists, SpecificData},
};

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

/// A Set Profile On message, which asks a device to enable a Profile at the address in the
/// header (M2-101 §7.8). This is not the same type as [`profile::SetProfileOn`], which is the
/// message stored without MUIDs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOn {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the address, and the Message
    /// Format Version decides whether the Channel count is sent.
    pub header: Header,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
    /// The Profile to enable.
    pub profile: ProfileId,
    /// The number of Channels the Profile uses. `None` if the sender uses Message Format
    /// Version 1, which has no such field. Use 0 for a Group or Function Block address.
    pub channels: Option<profile::Channels>,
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
    pub profile: ProfileId,
}

/// A Profile Enabled Report, which says a Profile is now enabled (M2-101 §7.10). It is
/// always sent to the Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnabledReport {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the address, and the Message
    /// Format Version decides whether the Channel count is sent.
    pub header: Header,
    /// The Profile.
    pub profile: ProfileId,
    /// The number of Channels the Profile is now enabled on. `None` if the sender uses
    /// Message Format Version 1, which has no such field; 0 for a Group or Function Block
    /// address.
    pub channels: Option<profile::Channels>,
}

/// A Profile Disabled Report, which says a Profile is now disabled (M2-101 §7.11). It is
/// always sent to the Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DisabledReport {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the address, and the Message
    /// Format Version decides whether the Channel count is sent.
    pub header: Header,
    /// The Profile.
    pub profile: ProfileId,
    /// The number of Channels the Profile is now disabled on. `None` if the sender uses
    /// Message Format Version 1, which has no such field; 0 for a Group or Function Block
    /// address.
    pub channels: Option<profile::Channels>,
}

/// A Profile Added Report, which says a Profile is newly supported (M2-101 §7.4). It is sent
/// to the Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AddedReport {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address.
    pub header: Header,
    /// The Profile.
    pub profile: ProfileId,
}

/// A Profile Removed Report, which says a Profile is no longer supported (M2-101 §7.5). It
/// is sent to the Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RemovedReport {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address.
    pub header: Header,
    /// The Profile.
    pub profile: ProfileId,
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
    pub profile: ProfileId,
    /// The Inquiry Target, which says which detail is asked for.
    pub target: InquiryTarget,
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
    pub profile: ProfileId,
    /// The target answered, as it was in the Profile Details Inquiry.
    pub target: InquiryTarget,
    /// The data of that target.
    pub data: SevenBitData<U14>,
}

/// A message of this category: one variant for each row of its table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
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
