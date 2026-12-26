//! The messages that list a device's Profiles and turn them on and off.
//!
//! A *Profile* is an agreed way of behaving, such as "I act as a drawbar organ". There is one
//! struct here for each of these messages (M2-101 Table 4), and [`Message`] holds any of them.
//!
//! To have a conversation rather than build messages, use
//! [`initiator::Initiator`] on the asking side and [`responder`] on the answering side.
//!
//! The *address* of a message is in its header: one Channel, the whole Group, or the whole
//! Function Block.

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

/// "Which Profiles do you have?", at the address in the header (M2-101 §7.2). Goes to one device.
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

/// The answer: the Profiles that are on and off at the address in the header (M2-101 §7.3).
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

/// "Turn this Profile on", at the address in the header (M2-101 §7.8).
///
/// [`clip_file::SetProfileOn`] is a different type: the same request as stored in a file, with no
/// addresses.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOn {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the
    /// address. The version decides whether the Channel count is sent.
    pub header: Header,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
    /// The Profile to enable.
    pub profile: id::Id,
    /// How many Channels the Profile should use, 0 for a Group or Function Block. `None` from a
    /// sender on the older Message Format Version 1, which has no such field.
    pub channels: Option<NumberOfChannels>,
}

impl SetProfileOn {
    /// The Sub-ID#2 of the Set Profile On message, `0x22` (M2-101 §7.8).
    pub const SUB_ID_2: U7 = U7::new(0x22).unwrap();
}

/// "Turn this Profile off", at the address in the header (M2-101 §7.9).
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

/// "This Profile is now on." Always sent to everybody (M2-101 §7.10).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnabledReport {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the
    /// address. The version decides whether the Channel count is sent.
    pub header: Header,
    /// The Profile.
    pub profile: id::Id,
    /// How many Channels it is on, 0 for a Group or Function Block. `None` from a sender on Message
    /// Format Version 1.
    pub channels: Option<NumberOfChannels>,
}

impl EnabledReport {
    /// The Sub-ID#2 of the Profile Enabled Report message, `0x24` (M2-101 §7.10).
    pub const SUB_ID_2: U7 = U7::new(0x24).unwrap();
}

/// "This Profile is now off." Always sent to everybody (M2-101 §7.11).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DisabledReport {
    /// The sender, Device ID and Message Format Version of the message. The Device ID is the
    /// address. The version decides whether the Channel count is sent.
    pub header: Header,
    /// The Profile.
    pub profile: id::Id,
    /// How many Channels it is on, 0 for a Group or Function Block. `None` from a sender on Message
    /// Format Version 1.
    pub channels: Option<NumberOfChannels>,
}

impl DisabledReport {
    /// The Sub-ID#2 of the Profile Disabled Report message, `0x25` (M2-101 §7.11).
    pub const SUB_ID_2: U7 = U7::new(0x25).unwrap();
}

/// "I now support this Profile." Sent to everybody (M2-101 §7.4).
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

/// "I no longer support this Profile." Sent to everybody (M2-101 §7.5).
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

/// "Tell me one detail of how you do this Profile" (M2-101 §7.6).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DetailsInquiry {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address.
    pub header: Header,
    /// The MUID of the receiving device, the one asked.
    pub destination: Muid,
    /// The Profile.
    pub profile: id::Id,
    /// Which detail is asked for.
    pub target: InquiryTarget,
}

impl DetailsInquiry {
    /// The Sub-ID#2 of the Profile Details Inquiry message, `0x28` (M2-101 §7.6).
    pub const SUB_ID_2: U7 = U7::new(0x28).unwrap();
}

/// The detail asked for (M2-101 §7.7).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DetailsReply {
    /// The sender, Device ID and Message Format Version of the message.
    /// The Device ID is the address.
    pub header: Header,
    /// The MUID of the receiving device, the one that asked.
    pub destination: Muid,
    /// The Profile.
    pub profile: id::Id,
    /// The detail answered, as asked.
    pub target: InquiryTarget,
    /// The detail, as bytes.
    pub data: SevenBitData<U14>,
}

impl DetailsReply {
    /// The Sub-ID#2 of the Reply to Profile Details Inquiry message, `0x29` (M2-101 §7.7).
    pub const SUB_ID_2: U7 = U7::new(0x29).unwrap();
}

/// Any Profile Configuration message.
///
/// Each struct converts into it with `into()`.
///
/// See M2-101 §7 (Profile Configuration).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::header::Header;
/// use tutti_midi_ci::profile_configuration::{Inquiry, Message};
///
/// let inquiry = Inquiry {
///     header: Header::new(Muid::new(0x42).unwrap()),
///     destination: Muid::new(0x43).unwrap(),
/// };
/// let message: Message = inquiry.clone().into();
/// assert_eq!(message, Message::Inquiry(inquiry));
/// ```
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
    /// Data that a Profile's own specification defines. It goes to one device, or to everybody when
    /// the Profile says so (M2-101 §7.12).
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
