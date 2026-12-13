#![doc = include_str!("../README.md")]
//! MIDI-CI lets two MIDI devices discover each other before either knows what the
//! other speaks. It is **not** a UMP message type: a CI message is a byte payload
//! carried inside a System Exclusive message (sub-ID#1 `0x0D`), so it travels over MIDI 1.0
//! bytes and over SysEx7 packets alike. The payload has this layout:
//!
//! ```text
//!   7E <device_id> 0D <sub_id2> <ci_ver> <src_muid:4> <dst_muid:4> <body...>
//! ```
//!
//! [`message::Message::encode`] returns those bytes (without `F0` and `F7`) as a
//! [`payload::Payload`]. To send them, frame them with `wire::frame` from the
//! `tutti-midi1` crate for a MIDI 1.0 byte stream, or cut them into SysEx7 packets with
//! [`payload::Payload::packets`]. To read a message, pass the payload that a
//! `tutti_ump::sysex7::Assembler` completes to [`message::Message::decode`]; it takes a
//! `tutti_ump::sysex7::Payload`, which cannot hold a byte with its top bit set. A message
//! the codec cannot read comes back as an [`Unread`] that keeps what its header said, so
//! you can address the NAK that M2-101 §5.3 and §5.11 require.
//!
//! [`Message`](message::Message) only converts between bytes and values; it keeps no state
//! and sends nothing. [`Device`](device::Device) tracks one conversation. The types here
//! that wait for a reply take the current time as an argument, a [`tutti_ump::Instant`],
//! and report when they next need to be called with `deadline`. Create instants from
//! whatever clock your program uses. The crate requires `std`.
//!
//! The Profile Configuration mechanism is here; what each Profile defines (the Default
//! Control Change Mapping, GM2, Drawbar Organ, Rotary Speaker, Default Drum Note Map, Orchestral
//! Articulation and MPE Profiles) is `tutti-midi-ci-profiles`'. A device asks a [`profile_rule::Rule`]
//! before it enables a Profile, which a Profile's crate supplies.
//!
//! # Examples
//!
//! Two devices find each other with Discovery, then one asks the other which Profiles it
//! has. The program carries each message between them: here it is encoded to SysEx payload
//! bytes and decoded again, as a transport would.
//!
//! ```
//! use tutti_midi_ci::action::{Action, Event};
//! use tutti_midi_ci::device::Device;
//! use tutti_midi_ci::message::Message;
//! use tutti_midi_ci::profile_initiator::{self, Initiator};
//! use tutti_midi_ci::MaxSysexSize;
//! use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
//! use tutti_midi1::sysex::ManufacturerId;
//! use tutti_midi1::U7;
//! use tutti_ump::Instant;
//! use std::time::Duration;
//!
//! fn u7(n: u8) -> U7 {
//!     U7::new(n).unwrap()
//! }
//! let identity = IdentityReply {
//!     manufacturer: ManufacturerId::try_from([u7(0), u7(0x21), u7(0x09)]).unwrap(),
//!     family_code: [u7(1), u7(2)],
//!     family_member_code: [u7(3), u7(4)],
//!     software_revision_level: SoftwareRevisionLevel::from([u7(5), u7(6), u7(7), u7(8)]),
//! };
//! let builder = Device::builder(identity, MaxSysexSize::new(512).unwrap(), 8);
//! // Each device draws its MUID from the numbers its closure returns.
//! let random = |mut seed: u32| {
//!     move || {
//!         seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
//!         seed
//!     }
//! };
//!
//! let now = Instant::from_micros(0);
//! let mut a_out = Vec::new();
//! let mut a = builder.clone().start(random(1), now, &mut a_out);
//! let mut b_out = Vec::new();
//! let mut b = builder.start(random(2), now, &mut b_out);
//!
//! // Carries one message across: to bytes and back.
//! let across = |message: &Message| {
//!     let bytes = message.encode();
//!     Message::decode(bytes.payload())
//! };
//!
//! // `a` sent a Discovery; `b` answers it.
//! let discovery = a_out.iter().find_map(Action::message).unwrap();
//! let mut reply = Vec::new();
//! b.on_message(&across(discovery), now, &mut reply);
//! assert_eq!(reply.len(), 1);
//!
//! // The Reply tells `a` that `b` exists.
//! let mut found = Vec::new();
//! a.on_message(&across(reply[0].message().unwrap()), now, &mut found);
//! assert_eq!(found, [Action::Event(Event::Found(b.muid()))]);
//!
//! // `a` asks `b` for its Profiles. `b` offered none, so it answers with empty lists.
//! let mut out = Vec::new();
//! let mut initiator = Initiator::new(a.muid(), b.muid(), Duration::from_secs(1), now, &mut out);
//! let mut answer = Vec::new();
//! b.on_message(&across(out[0].message().unwrap()), now, &mut answer);
//! for action in &answer {
//!     let mut events: Vec<Action<profile_initiator::Event>> = Vec::new();
//!     initiator.on_message(&across(action.message().unwrap()), now, &mut events);
//! }
//! assert!(initiator.is_known());
//! assert!(initiator.table().is_empty());
//! ```
#![forbid(unsafe_code)]

pub mod action;
mod decoded;
pub mod device;
pub mod discovery;
mod endpoint;
pub mod escape;
pub mod handshake;
pub mod header;
mod inquiry;
pub mod link;
pub mod management;
pub mod message;
pub mod payload;
mod pe;
mod preamble;
mod process;
mod process_initiator;
pub mod process_inquiry;
pub mod profile;
pub mod profile_configuration;
pub mod profile_initiator;
pub mod profile_responder;
pub mod profile_rule;
pub mod property_exchange;
mod read;
pub mod seven_bit;
mod status;
mod text;
pub mod wait;

pub use action::Action;
pub use device::DISCOVERY_WINDOW;
pub use discovery::{
    DeviceBody, DiscoveryData, MaxSysexSize, ReplyData, ReplyVersion2, SUB_ID2_ACK,
    SUB_ID2_DISCOVERY, SUB_ID2_DISCOVERY_REPLY, SUB_ID2_ENDPOINT_INQUIRY, SUB_ID2_ENDPOINT_REPLY,
    SUB_ID2_INVALIDATE_MUID, SUB_ID2_NAK,
};
pub use endpoint::{EndpointInfo, EndpointStatus};

pub use inquiry::InquiryError;
pub use pe::{
    ChunkNo, ChunkNoError, ChunkPosition, MESSAGE_OVERHEAD, PE_MAX_CHUNK_DATA_LEN,
    PE_MAX_HEADER_LEN, RequestIds, SUB_ID2_PE_CAPABILITIES_INQUIRY, SUB_ID2_PE_CAPABILITIES_REPLY,
    SUB_ID2_PE_NOTIFY, SimultaneousRequests,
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
    ChannelsDetail, InquiryTarget, ManufacturerProfile, ProfileId, SUB_ID2_PROFILE_ADDED,
    SUB_ID2_PROFILE_DETAILS_INQUIRY, SUB_ID2_PROFILE_DETAILS_REPLY, SUB_ID2_PROFILE_DISABLED,
    SUB_ID2_PROFILE_ENABLED, SUB_ID2_PROFILE_INQUIRY, SUB_ID2_PROFILE_REMOVED,
    SUB_ID2_PROFILE_REPLY, SUB_ID2_PROFILE_SPECIFIC_DATA, SUB_ID2_SET_PROFILE_OFF,
    SUB_ID2_SET_PROFILE_ON, SetProfileOnError, StandardProfile,
};
pub use profile_responder::OfferError;
pub use profile_rule::AdmitAll;
pub use seven_bit::{LengthField, SevenBitData};
pub use status::{AckStatus, NakStatus, StatusCode, StatusDetails, StatusMessage};
pub use text::MessageText;
pub use wait::TimeoutWait;

pub(crate) use decoded::nak_message;
pub use decoded::{Decoded, Unread, UnreadReason};
pub use header::{Destination, Muid};

pub use preamble::{CI_SUB_ID_1, CI_VERSION, is_property_exchange, is_set_profile_on};
pub(crate) use preamble::{class_of, encode_preamble, is_universal_non_real_time};

#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
