//! [`PeData`]: the Property Data of a Resource, typed.

use std::iter;

use tutti_midi_ci::{MediaType, PeJson};
use tutti_ump::MidiChannel;

use crate::fields::{InvalidValueError, ModeId, PeDataError, PeDataValueError, PeMidiMode};
use crate::kind::{PeResource, StandardResource, UntypedResource};
use crate::resource::device_info::{PeDeviceInfo, PeJsonSchema};
use crate::resource::link::PeLink;
use crate::resource::list::EntryList;
use crate::resource::resource_list::PeResourceList;
use crate::resource::simple;
use crate::resource::spec::{self, Encode, Resource};
use crate::resource::state::PeState;
use crate::{
    PeAllCtrlEntry, PeChCtrlEntry, PeChannelEntry, PeCtrlMapEntry, PeModeEntry, PeProgramEntry,
    PeStateEntry,
};

/// What the Property Data of a Resource without a type holds.
#[derive(Clone, Debug, PartialEq)]
pub enum OpaqueBody {
    /// JSON.
    Json(PeJson),
    /// Data that is not JSON.
    Binary(PeBinary),
}

impl OpaqueBody {
    /// The data as it is sent before its encoding: the media type, none for
    /// JSON, and the bytes.
    #[must_use]
    pub fn to_wire(&self) -> (Option<MediaType>, Vec<u8>) {
        match self {
            Self::Json(json) => (None, json.encode()),
            Self::Binary(binary) => (Some(binary.media_type.clone()), binary.bytes.clone()),
        }
    }

    /// The media type of the data when it is not JSON.
    #[must_use]
    pub fn media_type(&self) -> Option<&MediaType> {
        match self {
            Self::Json(_) => None,
            Self::Binary(binary) => Some(&binary.media_type),
        }
    }

    /// The data, when it is JSON.
    #[must_use]
    pub fn json(&self) -> Option<&PeJson> {
        match self {
            Self::Json(json) => Some(json),
            Self::Binary(_) => None,
        }
    }
}

/// Property Data that is not JSON, with the media type its header declares
/// (M2-103 §6.1.5, §7.5); the media type is not `application/json`, the media
/// type of Property Data that has none declared (M2-103 §6.1).
#[derive(Clone, Debug, PartialEq)]
pub struct PeBinary {
    media_type: MediaType,
    bytes: Vec<u8>,
}

impl PeBinary {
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

/// The Property Data of a Resource this crate has no type for: a
/// manufacturer-specific Resource's, or a standard one's that is not modelled.
#[derive(Clone, Debug, PartialEq)]
pub struct PeOpaque {
    resource: UntypedResource,
    body: OpaqueBody,
}

impl PeOpaque {
    /// The Property Data `json` of `resource`. A standard Resource has a type, so
    /// its data is a [`PeData`] variant and not opaque:
    ///
    /// ```compile_fail,E0277
    /// use tutti_midi_ci::{PeJson, PeOpaque, StandardResource};
    ///
    /// let _ = PeOpaque::new(StandardResource::LocalOn, PeJson::Bool(true));
    /// ```
    #[must_use]
    pub fn new(resource: impl Into<UntypedResource>, json: PeJson) -> Self {
        Self {
            resource: resource.into(),
            body: OpaqueBody::Json(json),
        }
    }

    /// The Property Data `binary` of `resource`.
    #[must_use]
    pub fn binary(resource: impl Into<UntypedResource>, binary: PeBinary) -> Self {
        Self {
            resource: resource.into(),
            body: OpaqueBody::Binary(binary),
        }
    }

    /// The Resource.
    #[must_use]
    pub fn resource(&self) -> &UntypedResource {
        &self.resource
    }

    /// The Property Data.
    #[must_use]
    pub fn body(&self) -> &OpaqueBody {
        &self.body
    }
}

/// The Property Data of a Resource, as the type of that Resource.
///
/// [`decode`](Self::decode) reads the JSON of a Resource by its name and
/// [`to_json`](Self::to_json) writes it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PeData {
    /// ResourceList.
    ResourceList(PeResourceList),
    /// DeviceInfo.
    DeviceInfo(PeDeviceInfo),
    /// ChannelList.
    ChannelList(EntryList<PeChannelEntry>),
    /// JSONSchema.
    JsonSchema(PeJsonSchema),
    /// ModeList.
    ModeList(EntryList<PeModeEntry>),
    /// CurrentMode.
    CurrentMode(ModeId),
    /// ChannelMode.
    ChannelMode(PeMidiMode),
    /// BasicChannelRx.
    BasicChannelRx(MidiChannel),
    /// BasicChannelTx.
    BasicChannelTx(MidiChannel),
    /// ProgramList.
    ProgramList(EntryList<PeProgramEntry>),
    /// LocalOn.
    LocalOn(bool),
    /// ExternalSync.
    ExternalSync(bool),
    /// AllCtrlList.
    AllCtrlList(EntryList<PeAllCtrlEntry>),
    /// ChCtrlList.
    ChCtrlList(EntryList<PeChCtrlEntry>),
    /// CtrlMapList.
    CtrlMapList(EntryList<PeCtrlMapEntry>),
    /// StateList.
    StateList(EntryList<PeStateEntry>),
    /// State.
    State(PeState),
    /// A Resource with no type here.
    Opaque(PeOpaque),
}

/// What the Property Data of a Resource is to the wire: the JSON of a typed
/// Resource, or the body of one whose data may not be JSON (State, and a Resource
/// with no type).
enum Content<'a> {
    Typed(&'a dyn Encode),
    Body(&'a OpaqueBody),
}

impl PeData {
    /// The Resource and the content of the data: the one match over the
    /// variants.
    fn parts(&self) -> (PeResource, Content<'_>) {
        fn typed<'a>(
            resource: StandardResource,
            value: &'a dyn Encode,
        ) -> (PeResource, Content<'a>) {
            (PeResource::Standard(resource), Content::Typed(value))
        }
        match self {
            Self::ResourceList(v) => typed(StandardResource::ResourceList, v),
            Self::DeviceInfo(v) => typed(StandardResource::DeviceInfo, v),
            Self::ChannelList(v) => typed(StandardResource::ChannelList, v),
            Self::JsonSchema(v) => typed(StandardResource::JsonSchema, v),
            Self::ModeList(v) => typed(StandardResource::ModeList, v),
            Self::CurrentMode(v) => typed(StandardResource::CurrentMode, v),
            Self::ChannelMode(v) => typed(StandardResource::ChannelMode, v),
            Self::BasicChannelRx(v) => typed(StandardResource::BasicChannelRx, v),
            Self::BasicChannelTx(v) => typed(StandardResource::BasicChannelTx, v),
            Self::ProgramList(v) => typed(StandardResource::ProgramList, v),
            Self::LocalOn(v) => typed(StandardResource::LocalOn, v),
            Self::ExternalSync(v) => typed(StandardResource::ExternalSync, v),
            Self::AllCtrlList(v) => typed(StandardResource::AllCtrlList, v),
            Self::ChCtrlList(v) => typed(StandardResource::ChCtrlList, v),
            Self::CtrlMapList(v) => typed(StandardResource::CtrlMapList, v),
            Self::StateList(v) => typed(StandardResource::StateList, v),
            Self::State(v) => (
                PeResource::Standard(StandardResource::State),
                Content::Body(v.body()),
            ),
            Self::Opaque(v) => (
                PeResource::Untyped(v.resource.clone()),
                Content::Body(&v.body),
            ),
        }
    }

    /// The Resource the data belongs to.
    #[must_use]
    pub fn resource(&self) -> PeResource {
        self.parts().0
    }

    /// The Links the data carries: those of DeviceInfo, and of the entries of a
    /// ChannelList and a ProgramList.
    pub(super) fn links(&self) -> impl Iterator<Item = &PeLink> {
        match self.parts().1 {
            Content::Typed(value) => value.links(),
            Content::Body(_) => Box::new(iter::empty()),
        }
    }

    /// The Property Data as JSON, or `None` for the data of a Resource that is not
    /// JSON.
    #[must_use]
    pub fn to_json(&self) -> Option<PeJson> {
        match self.parts().1 {
            Content::Typed(value) => Some(value.to_json()),
            Content::Body(body) => body.json().cloned(),
        }
    }

    /// The media type of the data when it is not JSON.
    #[must_use]
    pub fn media_type(&self) -> Option<&MediaType> {
        match self.parts().1 {
            Content::Typed(_) => None,
            Content::Body(body) => body.media_type(),
        }
    }

    /// The Property Data as it is sent before its encoding: the media type, which is
    /// none for JSON, and the bytes.
    #[must_use]
    pub fn to_wire(&self) -> (Option<MediaType>, Vec<u8>) {
        match self.parts().1 {
            Content::Typed(value) => OpaqueBody::Json(value.to_json()).to_wire(),
            Content::Body(body) => body.to_wire(),
        }
    }

    /// Reads the Property Data `json` of `resource`.
    ///
    /// # Errors
    ///
    /// [`PeDataError`] for Property Data that is not the Resource's.
    pub fn decode(resource: impl Into<PeResource>, json: &PeJson) -> Result<Self, PeDataError> {
        match resource.into() {
            PeResource::Standard(standard) => Self::decode_standard(standard, json),
            PeResource::Untyped(untyped) => Ok(Self::Opaque(PeOpaque::new(untyped, json.clone()))),
        }
    }

    /// The one match over the standard Resources: each is its [`Resource`] row.
    fn decode_standard(resource: StandardResource, json: &PeJson) -> Result<Self, PeDataError> {
        match resource {
            StandardResource::ResourceList => spec::ResourceList::decode(json),
            StandardResource::DeviceInfo => spec::DeviceInfo::decode(json),
            StandardResource::ChannelList => spec::List::<PeChannelEntry>::decode(json),
            StandardResource::JsonSchema => spec::JsonSchema::decode(json),
            StandardResource::ModeList => spec::List::<PeModeEntry>::decode(json),
            StandardResource::CurrentMode => simple::CurrentMode::decode(json),
            StandardResource::ChannelMode => simple::ChannelMode::decode(json),
            StandardResource::BasicChannelRx => simple::BasicChannelRx::decode(json),
            StandardResource::BasicChannelTx => simple::BasicChannelTx::decode(json),
            StandardResource::ProgramList => spec::List::<PeProgramEntry>::decode(json),
            StandardResource::LocalOn => simple::LocalOn::decode(json),
            StandardResource::ExternalSync => simple::ExternalSync::decode(json),
            StandardResource::AllCtrlList => spec::List::<PeAllCtrlEntry>::decode(json),
            StandardResource::ChCtrlList => spec::List::<PeChCtrlEntry>::decode(json),
            StandardResource::CtrlMapList => spec::List::<PeCtrlMapEntry>::decode(json),
            StandardResource::StateList => spec::List::<PeStateEntry>::decode(json),
            StandardResource::State => Ok(Self::State(PeState::json(json.clone()))),
        }
    }

    /// Reads the Property Data `bytes` of `resource` that is of `media_type`: JSON
    /// when the media type is none or `application/json`, and otherwise the
    /// bytes of a Resource that has no type.
    ///
    /// # Errors
    ///
    /// [`PeDataError`] for JSON that is not the Resource's, and for data that is
    /// not JSON of a Resource that is typed.
    pub fn decode_bytes(
        resource: impl Into<PeResource>,
        media_type: Option<&MediaType>,
        bytes: &[u8],
    ) -> Result<Self, PeDataError> {
        let resource = resource.into();
        if resource == StandardResource::State {
            return PeState::from_wire(media_type, bytes).map(Self::State);
        }
        let Some(media_type) = media_type.filter(|m| !m.is_json()) else {
            let json = PeJson::try_from(bytes).map_err(|e| {
                PeDataError::new(resource.as_str(), PeDataValueError::NotValid(e.into()))
            })?;
            return Self::decode(resource, &json);
        };
        match resource {
            PeResource::Untyped(untyped) => Ok(Self::Opaque(PeOpaque::binary(
                untyped,
                PeBinary {
                    media_type: media_type.clone(),
                    bytes: bytes.to_vec(),
                },
            ))),
            PeResource::Standard(standard) => Err(PeDataError::new(
                standard.as_str(),
                PeDataValueError::NotValid(InvalidValueError::ResourceIsTyped),
            )),
        }
    }

    /// The pages of a List Resource joined: the entries of each page in order.
    ///
    /// # Errors
    ///
    /// [`PeDataError`] when a page is not an array of entries.
    pub(super) fn decode_pages(
        resource: &PeResource,
        pages: &[PeJson],
    ) -> Result<Self, PeDataError> {
        let mut all = Vec::new();
        for page in pages {
            all.extend_from_slice(spec::items(resource.as_str(), page)?);
        }
        Self::decode(resource, &PeJson::Array(all))
    }
}

#[cfg(test)]
mod tests;
