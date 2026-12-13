#![doc = include_str!("../README.md")]
//! The MIDI-CI message codec (M2-101): the header, the MUID, and Discovery,
//! Invalidate MUID, Inquiry: Endpoint, ACK and NAK, the Profile Configuration
//! messages, the Process Inquiry messages and the Property Exchange messages;
//! [`CiDevice`], the Management core over it; [`ProfileInitiator`], the
//! Initiator's side of Profile Configuration; and [`ProcessInitiator`], that of
//! Process Inquiry.
//!
//! MIDI-CI lets two MIDI devices discover each other before either knows what the
//! other speaks. It is **not** a UMP message type: a CI message is a byte payload
//! carried inside a SysEx (sub-ID#1 `0x0D`), so it travels over MIDI 1.0 bytes
//! and over SysEx7 packets alike. The codec is over the payload bytes of a SysEx
//! message:
//!
//! ```text
//!   7E <device_id> 0D <sub_id2> <ci_ver> <src_muid:4> <dst_muid:4> <body...>
//! ```
//!
//! [`CiMessage::encode`] returns those bytes (without `F0` and `F7`) as a [`CiPayload`]; frame
//! them with `tutti_midi1::wire::frame` for a byte stream, or into SysEx7 packets
//! ([`CiPayload::packets`]), and hand
//! the payload a `tutti_ump::sysex7::Assembler` completes to [`CiMessage::decode`], which takes a `tutti_ump::sysex7::Payload`: a byte
//! with its top bit set cannot be written.
//! A message the codec cannot read comes back as an [`Unread`] that keeps what
//! its header said, so the NAK that §5.3 and §5.11 require can be addressed.
//! The codec holds no state and no transport; the state machine over it is
//! [`CiDevice`], and nothing reads a clock: time is an argument.
//!
//! The crate needs `std`: the machines name `Instant` (re-exported as [`web_time`], which is
//! `std::time` off the web) and the Property Exchange state shares `Arc`.
//!
//! The Profile Configuration mechanism is here; what each Profile defines (the Default
//! Control Change Mapping, GM2, Drawbar Organ, Rotary Speaker, Default Drum Note Map, Orchestral
//! Articulation and MPE Profiles) is `tutti-midi-ci-profiles`'. A device asks a [`ProfileRule`]
//! before it enables a Profile, which a Profile's crate supplies.
#![forbid(unsafe_code)]

mod action;
mod decoded;
mod device;
mod device_id;
mod discovery;
mod endpoint;
pub mod escape;
pub mod handshake;
mod header;
mod profile_initiator;
mod inquiry;
pub mod link;
pub mod management;
mod message;
mod payload;
mod pe;
mod preamble;
mod process;
mod process_initiator;
pub mod process_inquiry;
mod profile;
pub mod profile_configuration;
mod profile_responder;
mod profile_rule;
pub mod property_exchange;
mod read;
mod seven_bit;
mod status;
mod text;
mod wait;

pub use web_time;

pub use action::{Action, CiEvent};
pub use device::{CiDevice, CiDeviceBuilder, CiPeer, DEFAULT_MAX_PEERS, DISCOVERY_WINDOW};
pub use discovery::{
    CiCategories, DeviceBody, DiscoveryData, MaxSysexSize, ReplyData, ReplyVersion2, SUB_ID2_ACK,
    SUB_ID2_DISCOVERY, SUB_ID2_DISCOVERY_REPLY, SUB_ID2_ENDPOINT_INQUIRY, SUB_ID2_ENDPOINT_REPLY,
    SUB_ID2_INVALIDATE_MUID, SUB_ID2_NAK,
};
pub use endpoint::{EndpointInfo, EndpointStatus};
pub use profile_initiator::{
    ProfileChange, ProfileEntry, ProfileEvent, ProfileInitiator, ProfileOutcome, ProfileRequest,
    ProfileRequestError, ProfileTable,
};
pub use inquiry::InquiryError;
pub use pe::{
    ChunkNo, ChunkPosition, ChunkTotal, MESSAGE_OVERHEAD, NoChunkZero, PE_MAX_CHUNK_DATA_LEN,
    PE_MAX_HEADER_LEN, PeCapabilities, PeChunk, PeChunkError, PeCiMessage, PeMessageKind,
    PeRequestId, PeTransaction, PeVersion, RequestIds, SUB_ID2_PE_CAPABILITIES_INQUIRY,
    SUB_ID2_PE_CAPABILITIES_REPLY, SUB_ID2_PE_NOTIFY, SimultaneousRequests,
};
pub use process::{
    ChannelControllers, DataControl, NoteData, ProcessFeatures, ReportScope,
    SUB_ID2_MESSAGE_REPORT_END, SUB_ID2_MESSAGE_REPORT_INQUIRY, SUB_ID2_MESSAGE_REPORT_REPLY,
    SUB_ID2_PROCESS_CAPABILITIES_INQUIRY, SUB_ID2_PROCESS_CAPABILITIES_REPLY, SystemMessages,
};
pub use process_initiator::{
    ProcessError, ProcessEvent, ProcessInitiator, ReportEvent, ReportRequest,
};
pub use profile::{
    ChannelsDetail, CountedVersion, InquiryTarget, ManufacturerProfile, ProfileChannels,
    ProfileFormat, ProfileId, ProfileList, ProfileListError, ProfileLists, ProfileOnRequest,
    ProfileSpecificData, ProfileState, ProfileTarget, SUB_ID2_PROFILE_ADDED,
    SUB_ID2_PROFILE_DETAILS_INQUIRY, SUB_ID2_PROFILE_DETAILS_REPLY, SUB_ID2_PROFILE_DISABLED,
    SUB_ID2_PROFILE_ENABLED, SUB_ID2_PROFILE_INQUIRY, SUB_ID2_PROFILE_REMOVED,
    SUB_ID2_PROFILE_REPLY, SUB_ID2_PROFILE_SPECIFIC_DATA, SUB_ID2_SET_PROFILE_OFF,
    SUB_ID2_SET_PROFILE_ON, SetProfileOnError, StandardProfile,
};
pub use profile_responder::{OfferError, ProfileOffer, ProfileOfferEntry};
pub use profile_rule::{AdmitAll, ProfileRule};
pub use seven_bit::{LengthField, ProfileDataError, SevenBitData};
pub use status::{AckStatus, NakStatus, PeTerminator, StatusCode, StatusDetails, StatusMessage};
pub use text::MessageText;
pub use wait::{PEER_REPLY_TIMEOUT, TimeoutWait};
pub(crate) use wait::{deadline_passed, sooner};

pub(crate) use decoded::nak_message;
pub use decoded::{Decoded, Unread, UnreadReason};
pub use device_id::{CiDeviceId, CiDeviceIdError};
pub use header::{CiHeader, Destination, Muid};
pub use message::CiMessage;
pub use payload::CiPayload;
pub use preamble::{CI_SUB_ID_1, CI_VERSION, is_property_exchange, is_set_profile_on};
pub(crate) use preamble::{class_of, encode_preamble, is_universal_non_real_time};

#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
