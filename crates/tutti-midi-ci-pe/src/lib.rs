#![doc = include_str!("../README.md")]
//! The standard Resources of Property Exchange, typed (M2-103 §8 to §14, M2-105
//! to M2-109, M2-111, M2-112, M2-117), over the Property Exchange core of `tutti-midi-ci`.
//!
//! [`PeData`] is the Property Data of a standard Resource (ResourceList, DeviceInfo,
//! ChannelList, JSONSchema, ModeList, CurrentMode, ChannelMode, BasicChannelRx and Tx,
//! ProgramList, LocalOn, ExternalSync, AllCtrlList, ChCtrlList, CtrlMapList, StateList,
//! State), typed; [`ResourceInitiator`] makes checked Get, Set and Subscribe calls over
//! [`PeInitiator`], walks paginated lists and keeps the data of a
//! Subscription; [`ResourceResponder`] serves the [`ResourceStore`] it is handed and tells
//! subscribers what changes. A device's states are saved with
//! [`ResourceInitiator::get_state`] as a [`SavedState`], which
//! [`ResourceInitiator::restore_state`] sends back to the device it came from only.
//!
//! A Property Exchange header, as the JSON the spec lays out:
//!
//! ```
//! use tutti_midi_ci::MaxSysexSize;
//! use tutti_midi_ci_pe::header::{PeHeader, PeRequest, ResourceName};
//!
//! let request = PeRequest::new(ResourceName::new("ChannelList").unwrap());
//! let bytes = PeHeader::Request(request.clone()).encode(MaxSysexSize::new(512).unwrap()).unwrap();
//! assert_eq!(bytes, br#"{"resource":"ChannelList"}"#);
//! assert_eq!(PeHeader::try_from(bytes.as_slice()), Ok(PeHeader::Request(request)));
//! ```
//!
//! A message sent in chunks, and received:
//!
//! ```
//! use std::time::Instant;
//! use tutti_midi_ci::{MaxSysexSize, Muid, PeMessageKind, PeRequestId};
//! use tutti_midi_ci_pe::chunk::{
//!     BufferLimit, PeFlowControl, PeReassembler, PeReassemblyLimits, PeStep, StreamLimit,
//!     split_message,
//! };
//! use tutti_midi_ci_pe::encoding::{BodyLimit, PeEncoding, decode_body, encode_body};
//! use tutti_midi_ci_pe::header::{PeHeader, PeRequest, ResourceName};
//!
//! let header = PeHeader::Request(PeRequest::new(ResourceName::new("State").unwrap()));
//! let body: Vec<u8> = (0..=255).cycle().take(400).collect();
//! let wire = encode_body(PeEncoding::Mcoded7, &body).unwrap();
//! let chunks =
//!     split_message(PeRequestId::new(1).unwrap(), &header, &wire, MaxSysexSize::new(128).unwrap()).unwrap();
//! assert!(chunks.len() > 1);
//!
//! let mut inbox = PeReassembler::new(PeReassemblyLimits {
//!     streams: StreamLimit::new(4).unwrap(),
//!     bytes: BufferLimit::new(1 << 16).unwrap(),
//! });
//! let (peer, now) = (Muid::new(7).unwrap(), Instant::now());
//! let mut done = None;
//! for chunk in chunks {
//!     let step = inbox.push(peer, PeMessageKind::SET_INQUIRY, chunk, PeFlowControl::Off, now);
//!     if let Ok(PeStep::Complete { message, .. }) = step {
//!         done = Some(message);
//!     }
//! }
//! let message = done.unwrap();
//! assert_eq!(message.header, header);
//! let limit = BodyLimit::new(4096).unwrap();
//! assert_eq!(decode_body(PeEncoding::Mcoded7, &message.body, limit).unwrap(), body);
//! ```

#![forbid(unsafe_code)]

mod cache;
pub mod chunk;
mod client;
mod data;
mod deadline;
pub mod encoding;
mod fields;
mod handshake;
pub mod header;
mod initiator;
mod kind;
mod link;
mod request;
mod resource;
mod server;
pub mod status;
mod store;

pub use cache::PeCacheScope;
pub use client::{
    CallError, CallId, MAX_LIST_ENTRIES, PaginationError, ResourceAction, ResourceError,
    ResourceEvent, ResourceInitiator, UpdateKind,
};
pub use data::{OpaqueBody, PeBinary, PeData, PeOpaque};
pub use fields::{
    ClusterKind, Conflict, CtrlKind, CtrlValueKind, ExpectedJson, ExtensionError,
    InvalidValueError, ModeId, ParamPath, ParamPathError, PeBankProgram, PeChannel, PeDataError,
    PeDataValueError, PeExtensions, PeMidiModeError, PeText, Place, Priority, RoleName,
    SignificantBits, StepCount, TypeHint, midi_mode,
};
pub use initiator::{
    PeCall, PeChange, PeError, PeEvent, PeGet, PeInitiator, PeNotification, PeReplyError,
    PeResponse, PeSet, PeSettings, PeSubscribed, PeTransactionError,
};
pub use kind::{
    CanSet, CustomResource, PeResource, ResIdUse, ResourceDefaults, StandardResource,
    UnmodelledResource, UntypedResource,
};
pub use request::{
    ActionError, RequestRefusedError, ResourceGet, ResourceSet, ResourceTarget, SetBody,
};
pub use resource::channels::{ChannelPlacement, ClusterRuleError, PeChannelEntry, PeCluster};
pub use resource::controllers::{
    CcIndex, ControllerIndexError, ControllerListError, CtrlControl, CtrlRange, PeAllCtrlEntry,
    PeChCtrlEntry, PeController, PeCtrl, PeCtrlMapEntry,
};
pub use resource::device_info::{PeDeviceInfo, PeJsonSchema};
pub use resource::link::{
    ColumnSource, ConfirmIcon, ConfirmType, Confirmation, LinkRole, PeColumn, PeLink,
    SelectorAction, SimpleAction,
};
pub use resource::list::EntryList;
pub use resource::programs::{PeModeEntry, PeProgramEntry, ProgramCategory};
pub use resource::resource_list::{
    EntryError, PeResourceList, ResourceEntry, ResourceEntryBuilder,
};
#[cfg(feature = "serde")]
pub use resource::state::SavedStateError;
pub use resource::state::{
    Arrival, CommonState, GetStateError, PeState, PeStateEntry, RefusedAt, RestoreError,
    SavedState, StateDevice, StateDeviceError, StateId, StateRev, StateSize, StateStamp,
    StateVerdict, UnixSeconds,
};
pub use server::{
    DEFAULT_MAX_SUBSCRIPTIONS, PublishError, ResourceResponder, ResponderAction, ResponderEvent,
    ResponderSettings,
};
pub use store::{ResourceStore, StoreError};

#[cfg(test)]
mod testing;
