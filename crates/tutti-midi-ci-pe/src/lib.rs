#![doc = include_str!("../README.md")]
//!
//! [`data::Property`] is the Property Data of a standard Resource, typed.
//!
//! # Examples
//!
//! Starting a [`ResourceInitiator`]: the first action it returns is the Capabilities Inquiry
//! to send to the peer.
//!
//! ```
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci::Muid;
//! use tutti_midi_ci::property_exchange::SimultaneousRequests;
//! use tutti_midi_ci::property_exchange::Capabilities;
//! use tutti_midi_ci_pe::chunk::{BufferLimit, ReassemblyLimits, MessageLimit};
//! use tutti_midi_ci_pe::encoding::BodyLimit;
//! use tutti_midi_ci_pe::exchange::Settings;
//! use tutti_midi_ci_pe::{ResourceAction, ResourceInitiator};
//! use tutti_ump::Instant;
//!
//! let settings = Settings {
//!     capabilities: Capabilities::new(SimultaneousRequests::new(4).unwrap()),
//!     receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize::new(512).unwrap(),
//!     reassembly: ReassemblyLimits {
//!         streams: MessageLimit::new(8).unwrap(),
//!         bytes: BufferLimit::new(1 << 16).unwrap(),
//!     },
//!     body_limit: BodyLimit::new(1 << 16).unwrap(),
//! };
//! // Instants are measured from an origin you choose, here the moment the program starts.
//! let origin = std::time::Instant::now();
//! let now = Instant::from_micros(origin.elapsed().as_micros() as u64);
//! let mut out: Vec<ResourceAction> = Vec::new();
//! let initiator = ResourceInitiator::new(
//!     Muid::new(1).unwrap(),
//!     Muid::new(2).unwrap(),
//!     settings,
//!     now,
//!     &mut out,
//! );
//! assert!(matches!(out.as_slice(), [ResourceAction::Send(_)]));
//! // Nothing is waiting on time yet beyond the Inquiry's reply.
//! assert!(initiator.deadline().is_some());
//! ```
//!
//! A Property Exchange header, as the JSON the spec lays out:
//!
//! ```
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci_pe::header::{self, ResourceName};
//!
//! let request = header::Request::new(ResourceName::new("ChannelList").unwrap());
//! let bytes = header::Data::Request(request.clone()).encode(ReceivableMaximumSysExMessageSize::new(512).unwrap()).unwrap();
//! assert_eq!(bytes, br#"{"resource":"ChannelList"}"#);
//! assert_eq!(header::Data::try_from(bytes.as_slice()), Ok(header::Data::Request(request)));
//! ```
//!
//! A message sent in chunks, and received:
//!
//! ```
//! use tutti_ump::Instant;
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci::Muid;
//! use tutti_midi_ci::property_exchange::MessageKind;
//! use tutti_midi_ci::property_exchange::RequestId;
//! use tutti_midi_ci_pe::chunk::{self, BufferLimit, FlowControl, Reassembler, ReassemblyLimits, MessageLimit, split_message};
//! use tutti_midi_ci_pe::encoding::{BodyLimit, Mutual, decode_body, encode_body};
//! use tutti_midi_ci_pe::header::{self, ResourceName};
//!
//! let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
//! let body: Vec<u8> = (0..=255).cycle().take(400).collect();
//! let wire = encode_body(Mutual::Mcoded7, &body).unwrap();
//! let chunks =
//!     split_message(RequestId::new(1).unwrap(), &header, &wire, ReceivableMaximumSysExMessageSize::new(128).unwrap()).unwrap();
//! assert!(chunks.len() > 1);
//!
//! let mut inbox = Reassembler::new(ReassemblyLimits {
//!     streams: MessageLimit::new(4).unwrap(),
//!     bytes: BufferLimit::new(1 << 16).unwrap(),
//! });
//! let (peer, now) = (Muid::new(7).unwrap(), Instant::from_micros(0));
//! let mut done = None;
//! for chunk in chunks {
//!     let step = inbox.push(peer, MessageKind::SET_INQUIRY, chunk, FlowControl::Off, now);
//!     if let Ok(chunk::Step::Complete { message, .. }) = step {
//!         done = Some(message);
//!     }
//! }
//! let message = done.unwrap();
//! assert_eq!(message.header, header);
//! let limit = BodyLimit::new(4096).unwrap();
//! assert_eq!(decode_body(Mutual::Mcoded7, &message.body, limit).unwrap(), body);
//! ```

#![forbid(unsafe_code)]

pub mod cache;
pub mod chunk;
mod client;
pub mod data;
pub mod encoding;
pub mod exchange;
pub mod fields;
pub mod header;
pub mod kind;
mod request;
pub mod resource;
mod server;
pub mod status;
mod store;

pub use client::{
    InquiryError, InquiryId, MAX_LIST_ENTRIES, PaginationError, ResourceAction, ResourceError,
    ResourceEvent, ResourceInitiator, UpdateKind,
};
pub use data::UntypedBody;
pub use fields::{
    ClusterType, ClusterTypeError, Conflict, CtrlType, CtrlTypeError, CtrlValueKind,
    CtrlValueKindError, ExpectedJson, InvalidValueError, ManufacturerSpecificError, ModeId,
    NumSigBits, ParamPath, ParamPathError, Path, Priority, RoleName, StepCount, TypeHint,
    TypeHintError, midi_mode,
};

pub use kind::{
    CanSet, CanSetError, CustomResource, ResIdUse, ResourceDefaults, StandardResource,
    UnknownResource, UntypedResource,
};
pub use request::{
    ActionError, RequestRefusedError, ResourceGet, ResourceSet, ResourceTarget, SetBody,
};
pub use resource::channels::{ChannelPlacement, ClusterRuleError};
pub use resource::controllers::{CcIndex, ControllerIndexError, ControllerListError, CtrlRange};

pub use resource::links::{
    ColumnSource, ConfirmIcon, ConfirmIconError, ConfirmType, ConfirmTypeError, Confirmation,
    LinkRole, SelectorAction, SimpleAction,
};
pub use resource::list::EntryList;
pub use resource::programs::ProgramCategory;
pub use resource::resource_list::{EntryError, ResourceEntry, ResourceEntryBuilder};
#[cfg(feature = "serde")]
pub use resource::state::SavedStateError;
pub use resource::state::{
    Arrival, CommonStateId, GetStateError, RefusedAt, RestoreError, SavedState, StateCheck,
    StateDevice, StateDeviceError, StateId, StateRev, StateSize, StateStamp, UnixSeconds,
};
pub use server::{
    PublishError, ResourceResponder, ResponderAction, ResponderEvent, ResponderSettings,
};
pub use store::{ResourceStore, StoreError};

#[cfg(test)]
mod testing;
