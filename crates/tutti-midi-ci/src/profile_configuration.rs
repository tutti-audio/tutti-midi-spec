//! The Profile Configuration messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use tutti_midi1::U14;

use crate::{
    InquiryTarget, Muid, ProfileId, SevenBitData,
    header::Header,
    profile::{self, Lists, SpecificData},
};

/// Profile Inquiry (M2-101 §7.2): asks which Profiles a device supports at
/// the address in the header. To one device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Inquiry {
    /// Addressing preamble; its Device ID is the address asked.
    pub header: Header,
    /// The device asked.
    pub destination: Muid,
}

/// Reply to Profile Inquiry (§7.3): the Profiles enabled and disabled at the
/// address in the header.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reply {
    /// Addressing preamble; its Device ID is the address described.
    pub header: Header,
    /// The device that asked.
    pub destination: Muid,
    /// The two lists.
    pub profiles: Lists,
}

/// Set Profile On (§7.8): enables a Profile at the address of the target. The
/// preamble's Device ID and `Number Channels Requested` are the target's,
/// so a Group or Function Block address with a count is not writable.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOn {
    /// Addressing preamble: its Device ID is the address, and its Message Format
    /// Version decides whether the count is on the wire.
    pub header: Header,
    /// The device asked.
    pub destination: Muid,
    /// The Profile to enable.
    pub profile: ProfileId,
    /// The Number of Channels Requested: `None` from a Version 1 sender, which has no
    /// count field. A Group or Function Block address has no count to give, so
    /// it writes 0.
    pub channels: Option<profile::Channels>,
}

/// Set Profile Off (§7.9): disables a Profile at the address in the header.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOff {
    /// Addressing preamble; its Device ID is the address.
    pub header: Header,
    /// The device asked.
    pub destination: Muid,
    /// The Profile to disable.
    pub profile: ProfileId,
}

/// Profile Enabled Report (§7.10): a Profile is now enabled. Always sent to the
/// Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnabledReport {
    /// Addressing preamble: its Device ID is the address, and its Message Format
    /// Version decides whether the count is on the wire.
    pub header: Header,
    /// The Profile.
    pub profile: ProfileId,
    /// The `Number Channels enabled`: `None` from a Version 1 sender, which has no
    /// such field; 0 for a Group or Function Block address.
    pub channels: Option<profile::Channels>,
}

/// Profile Disabled Report (§7.11): a Profile is now disabled. Always sent to the
/// Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DisabledReport {
    /// Addressing preamble: its Device ID is the address, and its Message Format
    /// Version decides whether the count is on the wire.
    pub header: Header,
    /// The Profile.
    pub profile: ProfileId,
    /// The `Number Channels disabled`: `None` from a Version 1 sender, which has no
    /// such field; 0 for a Group or Function Block address.
    pub channels: Option<profile::Channels>,
}

/// Profile Added Report (§7.4): a Profile is newly supported. To the
/// Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AddedReport {
    /// Addressing preamble; its Device ID is the address.
    pub header: Header,
    /// The Profile.
    pub profile: ProfileId,
}

/// Profile Removed Report (§7.5): a Profile is no longer supported. To the
/// Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RemovedReport {
    /// Addressing preamble; its Device ID is the address.
    pub header: Header,
    /// The Profile.
    pub profile: ProfileId,
}

/// Profile Details Inquiry (§7.6): asks for a detail of a Profile's
/// implementation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DetailsInquiry {
    /// Addressing preamble; its Device ID is the address.
    pub header: Header,
    /// The device asked.
    pub destination: Muid,
    /// The Profile.
    pub profile: ProfileId,
    /// What is asked.
    pub target: InquiryTarget,
}

/// Reply to Profile Details Inquiry (§7.7).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DetailsReply {
    /// Addressing preamble; its Device ID is the address.
    pub header: Header,
    /// The device that asked.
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
    /// Profile Inquiry (M2-101 §7.2): asks which Profiles a device supports at
    /// the address in the header. To one device.
    Inquiry(Inquiry),
    /// Reply to Profile Inquiry (§7.3): the Profiles enabled and disabled at the
    /// address in the header.
    Reply(Reply),
    /// Set Profile On (§7.8): enables a Profile at the address of the target. The
    /// preamble's Device ID and `Number Channels Requested` are the target's,
    /// so a Group or Function Block address with a count is not writable.
    SetProfileOn(SetProfileOn),
    /// Set Profile Off (§7.9): disables a Profile at the address in the header.
    SetProfileOff(SetProfileOff),
    /// Profile Enabled Report (§7.10): a Profile is now enabled. Always sent to the
    /// Broadcast MUID.
    EnabledReport(EnabledReport),
    /// Profile Disabled Report (§7.11): a Profile is now disabled. Always sent to the
    /// Broadcast MUID.
    DisabledReport(DisabledReport),
    /// Profile Added Report (§7.4): a Profile is newly supported. To the
    /// Broadcast MUID.
    AddedReport(AddedReport),
    /// Profile Removed Report (§7.5): a Profile is no longer supported. To the
    /// Broadcast MUID.
    RemovedReport(RemovedReport),
    /// Profile Details Inquiry (§7.6): asks for a detail of a Profile's
    /// implementation.
    DetailsInquiry(DetailsInquiry),
    /// Reply to Profile Details Inquiry (§7.7).
    DetailsReply(DetailsReply),
    /// Profile Specific Data (§7.12): data the Profile's specification defines.
    /// To one device or, when the Profile says so, to the Broadcast MUID.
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
