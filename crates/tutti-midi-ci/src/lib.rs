#![doc = include_str!("../README.md")]
//! The MIDI-CI message codec (M2-101): the header, the MUID, and Discovery,
//! Invalidate MUID, Inquiry: Endpoint, ACK and NAK, the Profile Configuration
//! messages, the Process Inquiry messages and the Property Exchange messages;
//! [`CiDevice`], the Management core over it; [`ProfileInitiator`], the
//! Initiator's side of Profile Configuration; [`ProcessInitiator`], that of
//! Process Inquiry; and [`PeInitiator`], that of Property Exchange.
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
//! them with `tutti_ump::midi1::frame` for a byte stream, or into SysEx7 packets
//! ([`CiPayload::packets`]), and hand
//! the payload a `tutti_ump::sysex::Sysex7Assembler` completes
//! (`Sysex7Message::payload`) to [`CiMessage::decode`], which takes a `Sysex7Payload`: a byte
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
//! Articulation and MPE Profiles) is `tutti-midi-profiles`'. A device asks a [`ProfileRule`]
//! before it enables a Profile, which a Profile's crate supplies.
#![forbid(unsafe_code)]

#[cfg(test)]
use tutti_ump::stream::ProductInstanceId;
#[cfg(test)]
use tutti_ump::{CiVersion, MidiChannel, MidiGroup, U7, U28};

mod action;
mod decoded;
mod device;
mod device_id;
mod discovery;
mod endpoint;
mod escape;
mod handshake;
mod header;
mod initiate;
mod initiator;
mod link;
mod message;
mod payload;
mod pe;
mod preamble;
mod process;
mod process_initiator;
mod profile;
mod profile_responder;
mod profile_rule;
mod read;
mod seven_bit;
mod status;
mod text;
mod wait;

pub use web_time;

pub use action::CiAction;
pub use device::{CiDevice, CiPeer, DEFAULT_MAX_PEERS, DISCOVERY_WINDOW};
pub use discovery::{
    CiCategories, DeviceBody, DiscoveryData, MaxSysexSize, ReplyData, ReplyVersion2, SUB_ID2_ACK,
    SUB_ID2_DISCOVERY, SUB_ID2_DISCOVERY_REPLY, SUB_ID2_ENDPOINT_INQUIRY, SUB_ID2_ENDPOINT_REPLY,
    SUB_ID2_INVALIDATE_MUID, SUB_ID2_NAK,
};
pub use endpoint::{EndpointInfo, EndpointStatus};
pub use initiate::Initiator;
pub use initiator::{
    ProfileAction, ProfileChange, ProfileEntry, ProfileInitiator, ProfileOutcome, ProfileRequest,
    ProfileRequestError, ProfileTable,
};
pub use pe::{
    BodyLimit, BufferLimit, ChunkNo, ChunkPosition, ChunkTotal, JsonPointer, JsonPointerError,
    MediaType, NoChunkZero, PE_JSON_MAX_DEPTH, PE_MAX_CHUNK_DATA_LEN, PE_MAX_HEADER_LEN,
    PE_TIMEOUT, Pairs, PartialError, PartialUpdate, PartialValue, PeAction, PeAnswer, PeBodyError,
    PeBuffered, PeCacheTime, PeCall, PeCapabilities, PeCapabilitiesOutcome, PeChange, PeChunk,
    PeChunkError, PeCiMessage, PeDecimal, PeEncoding, PeEndedBy, PeError, PeExpired, PeExtra,
    PeExtraError, PeFlowControl, PeGet, PeHeader, PeHeaderError, PeHeaderSizeError, PeHeld,
    PeInitiator, PeJson, PeJsonError, PeMessage, PeMessageKind, PeNotification, PeObject,
    PeOutcome, PePage, PeReassembler, PeReassemblyError, PeReassemblyLimits, PeReceived,
    PeRefusedError, PeReply, PeReplyError, PeRequest, PeRequestId, PeResponse, PeSet, PeSetScope,
    PeSettings, PeSignal, PeStatus, PeStatusClass, PeStep, PeStreamKey, PeSubscribed,
    PeSubscription, PeTextError, PeTransaction, PeUpdateCommand, PeVersion, PropertyName,
    PropertyNameError, RequestIds, ResourceId, ResourceName, SUB_ID2_PE_CAPABILITIES_INQUIRY,
    SUB_ID2_PE_CAPABILITIES_REPLY, SUB_ID2_PE_NOTIFY, SimultaneousRequests, StreamLimit,
    SubscribeId, UnlistedTextError, decode_body, encode_body, mcoded7, split_message,
};
pub use process::{
    ChannelControllers, DataControl, NoteData, ProcessFeatures, ReportScope,
    SUB_ID2_MESSAGE_REPORT_END, SUB_ID2_MESSAGE_REPORT_INQUIRY, SUB_ID2_MESSAGE_REPORT_REPLY,
    SUB_ID2_PROCESS_CAPABILITIES_INQUIRY, SUB_ID2_PROCESS_CAPABILITIES_REPLY, SystemMessages,
};
pub use process_initiator::{ProcessAction, ProcessError, ProcessInitiator, ReportRequest};
pub use profile::{
    ChannelsDetail, CountedVersion, InquiryTarget, ManufacturerProfile, ProfileChannels,
    ProfileFormat, ProfileId, ProfileList, ProfileListError, ProfileLists, ProfileOnRequest,
    ProfileSpecific, ProfileState, ProfileTarget, SUB_ID2_PROFILE_ADDED,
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
pub use device_id::{CiDeviceId, CiDeviceIdError, Whole};
pub use header::{CiHeader, Destination, Muid};
pub use message::CiMessage;
pub use payload::CiPayload;
pub use preamble::{CI_SUB_ID_1, CI_VERSION, is_property_exchange, is_set_profile_on};
pub(crate) use preamble::{class_of, encode_preamble, is_universal_non_real_time};

#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
