//! The Profile Configuration messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use tutti_midi1::U14;

use crate::{
    CiHeader, InquiryTarget, Muid, ProfileFormat, ProfileId, ProfileLists, ProfileSpecificData,
    SevenBitData,
};

/// Profile Inquiry (M2-101 §7.2): asks which Profiles a device supports at
/// the address in the header. To one device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProfileInquiry {
    /// Addressing preamble; its Device ID is the address asked.
    pub header: CiHeader,
    /// The device asked.
    pub destination: Muid,
}

/// Reply to Profile Inquiry (§7.3): the Profiles enabled and disabled at the
/// address in the header.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProfileReply {
    /// Addressing preamble; its Device ID is the address described.
    pub header: CiHeader,
    /// The device that asked.
    pub destination: Muid,
    /// The two lists.
    pub profiles: ProfileLists,
}

/// Set Profile On (§7.8): enables a Profile at the address of the target. The
/// preamble's Device ID and `Number Channels Requested` are the target's,
/// so a Group or Function Block address with a count is not writable.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOn {
    /// MUID of the sender.
    pub source: Muid,
    /// The Message Format Version, the address and the Channels requested
    /// there: a Version 1 sender has no count field.
    pub format: ProfileFormat,
    /// The device asked.
    pub destination: Muid,
    /// The Profile to enable.
    pub profile: ProfileId,
}

/// Set Profile Off (§7.9): disables a Profile at the address in the header.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOff {
    /// Addressing preamble; its Device ID is the address.
    pub header: CiHeader,
    /// The device asked.
    pub destination: Muid,
    /// The Profile to disable.
    pub profile: ProfileId,
}

/// Profile Enabled Report (§7.10): a Profile is now enabled. Always sent to the
/// Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProfileEnabled {
    /// MUID of the sender.
    pub source: Muid,
    /// The Message Format Version, the address and `Number Channels
    /// enabled` there: 0 for a Group or Function Block address, and none
    /// for a Version 1 sender, which has no such field.
    pub format: ProfileFormat,
    /// The Profile.
    pub profile: ProfileId,
}

/// Profile Disabled Report (§7.11): a Profile is now disabled. Always sent to the
/// Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProfileDisabled {
    /// MUID of the sender.
    pub source: Muid,
    /// The Message Format Version, the address and `Number Channels
    /// disabled` there: as [`ProfileEnabled`].
    pub format: ProfileFormat,
    /// The Profile.
    pub profile: ProfileId,
}

/// Profile Added Report (§7.4): a Profile is newly supported. To the
/// Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProfileAdded {
    /// Addressing preamble; its Device ID is the address.
    pub header: CiHeader,
    /// The Profile.
    pub profile: ProfileId,
}

/// Profile Removed Report (§7.5): a Profile is no longer supported. To the
/// Broadcast MUID.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProfileRemoved {
    /// Addressing preamble; its Device ID is the address.
    pub header: CiHeader,
    /// The Profile.
    pub profile: ProfileId,
}

/// Profile Details Inquiry (§7.6): asks for a detail of a Profile's
/// implementation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProfileDetailsInquiry {
    /// Addressing preamble; its Device ID is the address.
    pub header: CiHeader,
    /// The device asked.
    pub destination: Muid,
    /// The Profile.
    pub profile: ProfileId,
    /// What is asked.
    pub target: InquiryTarget,
}

/// Reply to Profile Details Inquiry (§7.7).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProfileDetailsReply {
    /// Addressing preamble; its Device ID is the address.
    pub header: CiHeader,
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
    ProfileInquiry(ProfileInquiry),
    /// Reply to Profile Inquiry (§7.3): the Profiles enabled and disabled at the
    /// address in the header.
    ProfileReply(ProfileReply),
    /// Set Profile On (§7.8): enables a Profile at the address of the target. The
    /// preamble's Device ID and `Number Channels Requested` are the target's,
    /// so a Group or Function Block address with a count is not writable.
    SetProfileOn(SetProfileOn),
    /// Set Profile Off (§7.9): disables a Profile at the address in the header.
    SetProfileOff(SetProfileOff),
    /// Profile Enabled Report (§7.10): a Profile is now enabled. Always sent to the
    /// Broadcast MUID.
    ProfileEnabled(ProfileEnabled),
    /// Profile Disabled Report (§7.11): a Profile is now disabled. Always sent to the
    /// Broadcast MUID.
    ProfileDisabled(ProfileDisabled),
    /// Profile Added Report (§7.4): a Profile is newly supported. To the
    /// Broadcast MUID.
    ProfileAdded(ProfileAdded),
    /// Profile Removed Report (§7.5): a Profile is no longer supported. To the
    /// Broadcast MUID.
    ProfileRemoved(ProfileRemoved),
    /// Profile Details Inquiry (§7.6): asks for a detail of a Profile's
    /// implementation.
    ProfileDetailsInquiry(ProfileDetailsInquiry),
    /// Reply to Profile Details Inquiry (§7.7).
    ProfileDetailsReply(ProfileDetailsReply),
    /// Profile Specific Data (§7.12): data the Profile's specification defines.
    /// To one device or, when the Profile says so, to the Broadcast MUID.
    ProfileSpecificData(ProfileSpecificData),
}

impl From<ProfileInquiry> for Message {
    fn from(message: ProfileInquiry) -> Self {
        Self::ProfileInquiry(message)
    }
}

impl From<ProfileReply> for Message {
    fn from(message: ProfileReply) -> Self {
        Self::ProfileReply(message)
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

impl From<ProfileEnabled> for Message {
    fn from(message: ProfileEnabled) -> Self {
        Self::ProfileEnabled(message)
    }
}

impl From<ProfileDisabled> for Message {
    fn from(message: ProfileDisabled) -> Self {
        Self::ProfileDisabled(message)
    }
}

impl From<ProfileAdded> for Message {
    fn from(message: ProfileAdded) -> Self {
        Self::ProfileAdded(message)
    }
}

impl From<ProfileRemoved> for Message {
    fn from(message: ProfileRemoved) -> Self {
        Self::ProfileRemoved(message)
    }
}

impl From<ProfileDetailsInquiry> for Message {
    fn from(message: ProfileDetailsInquiry) -> Self {
        Self::ProfileDetailsInquiry(message)
    }
}

impl From<ProfileDetailsReply> for Message {
    fn from(message: ProfileDetailsReply) -> Self {
        Self::ProfileDetailsReply(message)
    }
}

impl From<ProfileSpecificData> for Message {
    fn from(message: ProfileSpecificData) -> Self {
        Self::ProfileSpecificData(message)
    }
}
