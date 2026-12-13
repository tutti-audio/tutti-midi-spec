#![doc = include_str!("../README.md")]
//! The standard Resources of Property Exchange, typed (M2-103 §8 to §14, M2-105
//! to M2-109, M2-111, M2-112, M2-117), over the Property Exchange core of `tutti-midi-ci`.
//!
//! [`data::Property`] is the Property Data of a standard Resource (ResourceList, DeviceInfo,
//! ChannelList, JSONSchema, ModeList, CurrentMode, ChannelMode, BasicChannelRx and Tx,
//! ProgramList, LocalOn, ExternalSync, AllCtrlList, ChCtrlList, CtrlMapList, StateList,
//! State), typed; [`ResourceInitiator`] makes checked Get, Set and Subscribe calls over
//! [`exchange::Initiator`], walks paginated lists and keeps the data of a
//! Subscription; [`ResourceResponder`] serves the [`ResourceStore`] it is handed and tells
//! subscribers what changes. A device's states are saved with
//! [`ResourceInitiator::get_state`] as a [`SavedState`], which
//! [`ResourceInitiator::restore_state`] sends back to the device it came from only.
//!
//! A Property Exchange header, as the JSON the spec lays out:
//!
//! ```
//! use tutti_midi_ci::MaxSysexSize;
//! use tutti_midi_ci_pe::header::{self, ResourceName};
//!
//! let request = header::Request::new(ResourceName::new("ChannelList").unwrap());
//! let bytes = header::Data::Request(request.clone()).encode(MaxSysexSize::new(512).unwrap()).unwrap();
//! assert_eq!(bytes, br#"{"resource":"ChannelList"}"#);
//! assert_eq!(header::Data::try_from(bytes.as_slice()), Ok(header::Data::Request(request)));
//! ```
//!
//! A message sent in chunks, and received:
//!
//! ```
//! use tutti_ump::Instant;
//! use tutti_midi_ci::{MaxSysexSize, Muid, property_exchange::{MessageKind, RequestId}};
//! use tutti_midi_ci_pe::chunk::{self, BufferLimit, FlowControl, Reassembler, ReassemblyLimits, Simultaneous, split_message};
//! use tutti_midi_ci_pe::encoding::{BodyLimit, Mutual, decode_body, encode_body};
//! use tutti_midi_ci_pe::header::{self, ResourceName};
//!
//! let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
//! let body: Vec<u8> = (0..=255).cycle().take(400).collect();
//! let wire = encode_body(Mutual::Mcoded7, &body).unwrap();
//! let chunks =
//!     split_message(RequestId::new(1).unwrap(), &header, &wire, MaxSysexSize::new(128).unwrap()).unwrap();
//! assert!(chunks.len() > 1);
//!
//! let mut inbox = Reassembler::new(ReassemblyLimits {
//!     streams: Simultaneous::new(4).unwrap(),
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
    CallError, CallId, MAX_LIST_ENTRIES, PaginationError, ResourceAction, ResourceError,
    ResourceEvent, ResourceInitiator, UpdateKind,
};
pub use data::OpaqueBody;
pub use fields::{
    ClusterKind, ClusterKindError, Conflict, CtrlKind, CtrlKindError, CtrlValueKind,
    CtrlValueKindError, ExpectedJson, ExtensionError, InvalidValueError, ModeId, ParamPath,
    ParamPathError, Place, Priority, RoleName, SignificantBits, StepCount, TypeHint, TypeHintError,
    midi_mode,
};

pub use kind::{
    CanSet, CanSetError, CustomResource, ResIdUse, ResourceDefaults, StandardResource,
    UnmodelledResource, UntypedResource,
};
pub use request::{
    ActionError, RequestRefusedError, ResourceGet, ResourceSet, ResourceTarget, SetBody,
};
pub use resource::channels::{ChannelPlacement, ClusterRuleError};
pub use resource::controllers::{
    CcIndex, ControllerIndexError, ControllerListError, CtrlControl, CtrlRange,
};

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
    Arrival, CommonState, GetStateError, RefusedAt, RestoreError, SavedState, StateCheck,
    StateDevice, StateDeviceError, StateId, StateRev, StateSize, StateStamp, UnixSeconds,
};
pub use server::{
    PublishError, ResourceResponder, ResponderAction, ResponderEvent, ResponderSettings,
};
pub use store::{ResourceStore, StoreError};

#[cfg(test)]
mod testing;
