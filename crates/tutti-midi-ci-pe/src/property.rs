//! [`Data`]: the Property Data of a Resource, typed (M2-103 §6, §8), and the pieces it is read from.

use crate::resource;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use core::iter;
use core::num::TryFromIntError;

use tutti_midi1::MidiChannel;
use tutti_midi1::channel_mode;
use tutti_midi1::sysex::ManufacturerIdError;
use tutti_units::OutOfRange;

use crate::encoding::MutualError;
use crate::header::{self, JsonError, MediaType, PropertyName, PropertyNameError};
use crate::resource::Defined;
use crate::resource::Other;
use crate::resource::channels::{self, Channel, ClusterTypeError, ModeError};
use crate::resource::controllers::{
    AllCtrlEntry, ChCtrlEntry, ControllerIndexError, ControllerListError, CtrlMapEntry,
    CtrlTypeError, CtrlValueKindError, NumSigBits, ParamPathError, Priority, StepCount,
    TypeHintError,
};
use crate::resource::device_info;
use crate::resource::json_schema::Schema;
use crate::resource::links::{self, ConfirmIconError, ConfirmTypeError};
use crate::resource::list::EntryList;
use crate::resource::mode_list;
use crate::resource::mode_list::ModeId;
use crate::resource::program_list;
use crate::resource::resource_list::CanSetError;
use crate::resource::resource_list::{self, EntryError};
use crate::resource::simple;
use crate::resource::spec::{self, Encode, Resource};
use crate::resource::state;

mod errors;
mod manufacturer_specific;
mod readers;
mod scalars;
mod text;

pub use errors::*;
pub use manufacturer_specific::*;
pub(crate) use readers::*;
pub(crate) use scalars::*;
pub use text::Text;
pub(crate) use text::chars_between;

/// The Property Data of a Resource this crate has no Rust type for, as JSON or as bytes (M2-103 §6.1.5).
#[derive(Clone, Debug, PartialEq)]
pub enum OtherBody {
    /// JSON.
    Json(header::Json),
    /// Data that is not JSON.
    NonJson(NonJson),
}

impl OtherBody {
    /// The data as it is sent before its encoding: the media type, none for
    /// JSON, and the bytes.
    #[must_use]
    pub fn to_wire(&self) -> (Option<MediaType>, Vec<u8>) {
        match self {
            Self::Json(json) => (None, json.encode()),
            Self::NonJson(binary) => (Some(binary.media_type.clone()), binary.bytes.clone()),
        }
    }
}

/// Property Data that is not JSON, with the media type its header declares
/// (M2-103 §6.1.5, §7.5); the media type is not `application/json`, the media
/// type of Property Data that has none declared (M2-103 §6.1).
#[derive(Clone, Debug, PartialEq)]
pub struct NonJson {
    media_type: MediaType,
    bytes: Vec<u8>,
}

impl NonJson {
    /// The `bytes` of `media_type`, or `None` for `application/json`, which is
    /// the JSON form's.
    #[must_use]
    pub fn new(media_type: MediaType, bytes: Vec<u8>) -> Option<Self> {
        (!media_type.is_json()).then_some(Self { media_type, bytes })
    }

    /// The `bytes` that are no format a media type names:
    /// `application/octet-stream`.
    #[must_use]
    pub fn octet_stream(bytes: Vec<u8>) -> Self {
        Self {
            media_type: MediaType::OCTET_STREAM,
            bytes,
        }
    }

    /// The media type.
    #[must_use]
    pub fn media_type(&self) -> &MediaType {
        &self.media_type
    }

    /// The data, before its encoding.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// The Property Data of a Resource this crate has no Rust type for: a manufacturer's own
/// Resource, or one that no standard this crate covers defines (M2-103 §8.4).
#[derive(Clone, Debug, PartialEq)]
pub struct OtherData {
    resource: Other,
    body: OtherBody,
}

impl OtherData {
    /// The Property Data `json` of `resource`. A standard Resource has a type, so
    /// its data is a [`Data`] variant and not opaque:
    ///
    /// ```compile_fail,E0277
    /// use tutti_midi_ci_pe::Defined;
    /// use tutti_midi_ci_pe::property::OtherData;
    /// use tutti_midi_ci_pe::header::Json;
    ///
    /// let _ = OtherData::new(Defined::LocalOn, Json::Bool(true));
    /// ```
    #[must_use]
    pub fn new(resource: impl Into<Other>, json: header::Json) -> Self {
        Self {
            resource: resource.into(),
            body: OtherBody::Json(json),
        }
    }

    /// The Property Data `binary` of `resource`.
    #[must_use]
    pub fn binary(resource: impl Into<Other>, binary: NonJson) -> Self {
        Self {
            resource: resource.into(),
            body: OtherBody::NonJson(binary),
        }
    }

    /// The Resource.
    #[must_use]
    pub fn resource(&self) -> &Other {
        &self.resource
    }

    /// The Property Data.
    #[must_use]
    pub fn body(&self) -> &OtherBody {
        &self.body
    }
}

/// The Property Data of a Resource, as the type of that Resource (M2-103 §8).
///
/// [`decode`](Self::decode) reads the JSON of a Resource by its name and
/// [`to_json`](Self::to_json) writes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    /// The data of the `ResourceList` Resource.
    ResourceList(resource_list::List),
    /// The data of the `DeviceInfo` Resource.
    DeviceInfo(device_info::Info),
    /// The data of the `ChannelList` Resource.
    ChannelList(EntryList<channels::Entry>),
    /// The data of the `JSONSchema` Resource.
    JsonSchema(Schema),
    /// The data of the `ModeList` Resource.
    ModeList(EntryList<mode_list::Entry>),
    /// The data of the `CurrentMode` Resource.
    CurrentMode(ModeId),
    /// The data of the `channel_mode::Mode` Resource.
    ChannelMode(channel_mode::Mode),
    /// The data of the `BasicChannelRx` Resource: the Basic Channel the device receives on.
    BasicChannelRx(MidiChannel),
    /// The data of the `BasicChannelTx` Resource: the Basic Channel the device sends on.
    BasicChannelTx(MidiChannel),
    /// The data of the `ProgramList` Resource.
    ProgramList(EntryList<program_list::Entry>),
    /// The data of the `LocalOn` Resource.
    LocalOn(bool),
    /// The data of the `ExternalSync` Resource.
    ExternalSync(bool),
    /// The data of the `AllCtrlList` Resource.
    AllCtrlList(EntryList<AllCtrlEntry>),
    /// The data of the `ChCtrlList` Resource.
    ChCtrlList(EntryList<ChCtrlEntry>),
    /// The data of the `CtrlMapList` Resource.
    CtrlMapList(EntryList<CtrlMapEntry>),
    /// The data of the `StateList` Resource.
    StateList(EntryList<state::Entry>),
    /// The data of the `State` Resource.
    State(state::Body),
    /// The data of a Resource this crate has no Rust type for.
    Other(OtherData),
}

/// What the Property Data of a Resource is to the wire: the JSON of a typed
/// Resource, or the body of one whose data may not be JSON (State, and a Resource
/// with no type).
enum Content<'a> {
    Typed(&'a dyn Encode),
    Body(&'a OtherBody),
}

impl Data {
    /// The Resource and the content of the data: the one match over the
    /// variants.
    fn parts(&self) -> (resource::Resource, Content<'_>) {
        fn typed<'a>(
            resource: Defined,
            value: &'a dyn Encode,
        ) -> (resource::Resource, Content<'a>) {
            (resource::Resource::Defined(resource), Content::Typed(value))
        }
        match self {
            Self::ResourceList(v) => typed(Defined::ResourceList, v),
            Self::DeviceInfo(v) => typed(Defined::DeviceInfo, v),
            Self::ChannelList(v) => typed(Defined::ChannelList, v),
            Self::JsonSchema(v) => typed(Defined::JsonSchema, v),
            Self::ModeList(v) => typed(Defined::ModeList, v),
            Self::CurrentMode(v) => typed(Defined::CurrentMode, v),
            Self::ChannelMode(v) => typed(Defined::ChannelMode, v),
            Self::BasicChannelRx(v) => typed(Defined::BasicChannelRx, v),
            Self::BasicChannelTx(v) => typed(Defined::BasicChannelTx, v),
            Self::ProgramList(v) => typed(Defined::ProgramList, v),
            Self::LocalOn(v) => typed(Defined::LocalOn, v),
            Self::ExternalSync(v) => typed(Defined::ExternalSync, v),
            Self::AllCtrlList(v) => typed(Defined::AllCtrlList, v),
            Self::ChCtrlList(v) => typed(Defined::ChCtrlList, v),
            Self::CtrlMapList(v) => typed(Defined::CtrlMapList, v),
            Self::StateList(v) => typed(Defined::StateList, v),
            Self::State(v) => (
                resource::Resource::Defined(Defined::State),
                Content::Body(v.body()),
            ),
            Self::Other(v) => (
                resource::Resource::Other(v.resource.clone()),
                Content::Body(&v.body),
            ),
        }
    }

    /// The Resource the data belongs to.
    #[must_use]
    pub fn resource(&self) -> resource::Resource {
        self.parts().0
    }

    /// The Links the data carries: those of DeviceInfo, and of the entries of a
    /// ChannelList and a ProgramList.
    pub(super) fn links(&self) -> impl Iterator<Item = &links::Link> {
        match self.parts().1 {
            Content::Typed(value) => value.links(),
            Content::Body(_) => Box::new(iter::empty()),
        }
    }

    /// Returns the Property Data as JSON. If the data is not JSON, returns it as [`NonJson`] in
    /// the `Err` variant; its media type is [`NonJson::media_type`].
    ///
    /// # Errors
    ///
    /// Returns the [`NonJson`] the data is, when it is not JSON.
    pub fn to_json(&self) -> Result<header::Json, &NonJson> {
        match self.parts().1 {
            Content::Typed(value) => Ok(value.to_json()),
            Content::Body(OtherBody::Json(json)) => Ok(json.clone()),
            Content::Body(OtherBody::NonJson(binary)) => Err(binary),
        }
    }

    /// The Property Data as it is sent before its encoding: the media type, which is
    /// none for JSON, and the bytes.
    #[must_use]
    pub fn to_wire(&self) -> (Option<MediaType>, Vec<u8>) {
        match self.parts().1 {
            Content::Typed(value) => OtherBody::Json(value.to_json()).to_wire(),
            Content::Body(body) => body.to_wire(),
        }
    }

    /// Reads the Property Data `json` of `resource`.
    ///
    /// # Errors
    ///
    /// [`Error`] for Property Data that is not the Resource's.
    pub fn decode(
        resource: impl Into<resource::Resource>,
        json: &header::Json,
    ) -> Result<Self, Error> {
        match resource.into() {
            resource::Resource::Defined(standard) => Self::decode_standard(standard, json),
            resource::Resource::Other(untyped) => {
                Ok(Self::Other(OtherData::new(untyped, json.clone())))
            }
        }
    }

    /// The one match over the standard Resources: each is its [`Resource`] row.
    fn decode_standard(resource: Defined, json: &header::Json) -> Result<Self, Error> {
        match resource {
            Defined::ResourceList => spec::ResourceList::decode(json),
            Defined::DeviceInfo => spec::DeviceInfo::decode(json),
            Defined::ChannelList => spec::List::<channels::Entry>::decode(json),
            Defined::JsonSchema => spec::JsonSchema::decode(json),
            Defined::ModeList => spec::List::<mode_list::Entry>::decode(json),
            Defined::CurrentMode => simple::CurrentMode::decode(json),
            Defined::ChannelMode => simple::ChannelMode::decode(json),
            Defined::BasicChannelRx => simple::BasicChannelRx::decode(json),
            Defined::BasicChannelTx => simple::BasicChannelTx::decode(json),
            Defined::ProgramList => spec::List::<program_list::Entry>::decode(json),
            Defined::LocalOn => simple::LocalOn::decode(json),
            Defined::ExternalSync => simple::ExternalSync::decode(json),
            Defined::AllCtrlList => spec::List::<AllCtrlEntry>::decode(json),
            Defined::ChCtrlList => spec::List::<ChCtrlEntry>::decode(json),
            Defined::CtrlMapList => spec::List::<CtrlMapEntry>::decode(json),
            Defined::StateList => spec::List::<state::Entry>::decode(json),
            Defined::State => Ok(Self::State(state::Body::json(json.clone()))),
        }
    }

    /// Reads the Property Data `bytes` of `resource` that is of `media_type`: JSON
    /// when the media type is none or `application/json`, and otherwise the
    /// bytes of a Resource that has no type.
    ///
    /// # Errors
    ///
    /// [`Error`] for JSON that is not the Resource's, and for data that is
    /// not JSON of a Resource that is typed.
    pub fn decode_bytes(
        resource: impl Into<resource::Resource>,
        media_type: Option<&MediaType>,
        bytes: &[u8],
    ) -> Result<Self, Error> {
        let resource = resource.into();
        if resource == Defined::State {
            return state::Body::from_wire(media_type, bytes).map(Self::State);
        }
        let Some(media_type) = media_type.filter(|m| !m.is_json()) else {
            let json = header::Json::try_from(bytes)
                .map_err(|e| Error::new(resource.as_str(), ValueError::NotValid(e.into())))?;
            return Self::decode(resource, &json);
        };
        match resource {
            resource::Resource::Other(untyped) => Ok(Self::Other(OtherData::binary(
                untyped,
                NonJson {
                    media_type: media_type.clone(),
                    bytes: bytes.to_vec(),
                },
            ))),
            resource::Resource::Defined(standard) => Err(Error::new(
                standard.as_str(),
                ValueError::NotValid(InvalidValueError::ResourceIsTyped),
            )),
        }
    }

    /// The pages of a List Resource joined: the entries of each page in order.
    ///
    /// # Errors
    ///
    /// [`Error`] when a page is not an array of entries.
    pub(super) fn decode_pages(
        resource: &resource::Resource,
        pages: &[header::Json],
    ) -> Result<Self, Error> {
        let mut all = Vec::new();
        for page in pages {
            all.extend_from_slice(spec::items(resource.as_str(), page)?);
        }
        Self::decode(resource, &header::Json::Array(all))
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod values_tests;
