//! The data of each Resource as a Rust type: [`Data`] (M2-103 §6, §8).
//!
//! A Resource (one named thing that can be read or set) carries its value as Property Data, mostly
//! JSON. You read that data into a [`Data`], or build a [`Data`] and turn it back into JSON or
//! bytes.
//!
//! # Examples
//!
//! Reading the answer to "is local control on?", then writing it back:
//!
//! ```
//! use tutti_midi_ci_pe::header::Json;
//! use tutti_midi_ci_pe::property::Data;
//! use tutti_midi_ci_pe::resource::Defined;
//!
//! let data = Data::decode(Defined::LocalOn, &Json::Bool(true)).unwrap();
//! assert_eq!(data, Data::LocalOn(true));
//! assert_eq!(data.to_json(), Ok(Json::Bool(true)));
//! ```

use crate::resource;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::iter;
use core::num::TryFromIntError;

use tutti_midi1::MidiChannel;
use tutti_midi1::channel_mode;
use tutti_midi1::sysex::ManufacturerIdError;
use tutti_ump::midi2::StepCount;
use tutti_units::OutOfRange;

use crate::encoding::MutualError;
use crate::header::{self, JsonError, MediaType, PropertyName, PropertyNameError};
use crate::resource::Defined;
use crate::resource::Other;
use crate::resource::channels::{self, Channel, ClusterTypeError, ModeError};
use crate::resource::controllers::{
    AllCtrlEntry, ChCtrlEntry, ControllerIndexError, ControllerListError, CtrlMapEntry,
    CtrlTypeError, CtrlValueKindError, NumSigBits, ParamPathError, Priority, TypeHintError,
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

/// A property name that does not follow the Property Exchange style (M2-103 §6.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the property name {name:?} is not camelCase letters and digits")]
pub struct PropertyStyleError {
    /// The name.
    pub name: String,
}

impl header::Json {
    /// Whether every property name in `json` is camelCase ASCII that is not all digits, or `x-` and
    /// such a name.
    fn check_style(&self) -> Result<(), PropertyStyleError> {
        match self {
            header::Json::Object(object) => object.iter().try_for_each(|(name, value)| {
                let bare = name.strip_prefix("x-").unwrap_or(name);
                let styled = bare.bytes().all(|b| b.is_ascii_alphanumeric())
                    && bare.bytes().any(|b| b.is_ascii_alphabetic());
                if !styled {
                    return Err(PropertyStyleError { name: name.clone() });
                }
                value.check_style()
            }),
            header::Json::Array(items) => items.iter().try_for_each(header::Json::check_style),
            _ => Ok(()),
        }
    }
}

/// The data of a Resource this crate has no Rust type for: JSON, or plain bytes (M2-103 §6.1.5).
#[derive(Clone, Debug, PartialEq)]
pub enum OtherBody {
    /// Data that is JSON.
    Json(header::Json),
    /// Data in another format, such as a binary file.
    NonJson(NonJson),
}

impl OtherBody {
    /// Returns the media type and the bytes to send, before they are encoded.
    ///
    /// The media type (the name of a data format) is `None` for JSON.
    ///
    /// # Examples
    ///
    /// JSON is written out as text, with no media type:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::property::OtherBody;
    ///
    /// let body = OtherBody::Json(Json::Bool(true));
    /// assert_eq!(body.to_wire(), (None, b"true".to_vec()));
    /// ```
    #[must_use]
    pub fn to_wire(&self) -> (Option<MediaType>, Vec<u8>) {
        match self {
            Self::Json(json) => (None, json.encode()),
            Self::NonJson(binary) => (Some(binary.media_type.clone()), binary.bytes.clone()),
        }
    }
}

/// Data that is not JSON, with the media type that names its format (M2-103 §6.1.5, §7.5).
///
/// The media type is never `application/json`. Data that names no media type is JSON (M2-103 §6.1).
#[derive(Clone, Debug, PartialEq)]
pub struct NonJson {
    media_type: MediaType,
    bytes: Vec<u8>,
}

impl NonJson {
    /// Creates data of `media_type`, or returns `None` if that type is `application/json`.
    ///
    /// Use [`OtherBody::Json`] for JSON.
    ///
    /// # Examples
    ///
    /// A text file is accepted and JSON is refused:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::MediaType;
    /// use tutti_midi_ci_pe::property::NonJson;
    ///
    /// let text = MediaType::try_from("text/plain").unwrap();
    /// assert!(NonJson::new(text, b"hi".to_vec()).is_some());
    /// assert!(NonJson::new(MediaType::JSON, b"{}".to_vec()).is_none());
    /// ```
    #[must_use]
    pub fn new(media_type: MediaType, bytes: Vec<u8>) -> Option<Self> {
        (!media_type.is_json()).then_some(Self { media_type, bytes })
    }

    /// Creates data of type `application/octet-stream`: bytes with no more exact name.
    ///
    /// # Examples
    ///
    /// Wrapping three bytes:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::MediaType;
    /// use tutti_midi_ci_pe::property::NonJson;
    ///
    /// let data = NonJson::octet_stream(vec![1, 2, 3]);
    /// assert_eq!(data.media_type(), &MediaType::OCTET_STREAM);
    /// assert_eq!(data.as_bytes(), [1, 2, 3]);
    /// ```
    #[must_use]
    pub fn octet_stream(bytes: Vec<u8>) -> Self {
        Self {
            media_type: MediaType::OCTET_STREAM,
            bytes,
        }
    }

    /// Returns the media type.
    #[must_use]
    pub fn media_type(&self) -> &MediaType {
        &self.media_type
    }

    /// Returns the bytes, before any encoding.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// The data of a Resource this crate has no Rust type for.
///
/// Such a Resource is a manufacturer's own, or one that no standard this crate covers defines
/// (M2-103 §8.4). [`Data::Other`] carries it.
#[derive(Clone, Debug, PartialEq)]
pub struct OtherData {
    resource: Other,
    body: OtherBody,
}

impl OtherData {
    /// Creates the data of `resource` from JSON whose property names follow the Property Exchange
    /// style (M2-103 §6.1, §8.4): camelCase letters and digits, not all digits, or `x-` and such a
    /// name.
    ///
    /// # Errors
    ///
    /// Returns [`PropertyStyleError`] for the first name, at any depth, that does not.
    ///
    /// # Examples
    ///
    /// The data of a manufacturer's own Resource, whose name starts with `X-`:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::property::{OtherBody, OtherData};
    /// use tutti_midi_ci_pe::resource::Custom;
    ///
    /// let data = OtherData::new(Custom::new("X-Colour").unwrap(), Json::from("red")).unwrap();
    /// assert_eq!(data.resource().as_str(), "X-Colour");
    /// assert_eq!(data.body(), &OtherBody::Json(Json::from("red")));
    /// ```
    ///
    /// A standard Resource has a type, so its data is another [`Data`] variant. This does not
    /// compile:
    ///
    /// ```compile_fail,E0277
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::property::OtherData;
    /// use tutti_midi_ci_pe::header::Json;
    ///
    /// let _ = OtherData::new(Defined::LocalOn, Json::Bool(true));
    /// ```
    pub fn new(resource: impl Into<Other>, json: header::Json) -> Result<Self, PropertyStyleError> {
        json.check_style()?;
        Ok(Self::from_wire(resource.into(), json))
    }

    /// The data as a peer sent it, whatever its names.
    pub(crate) fn from_wire(resource: Other, json: header::Json) -> Self {
        Self {
            resource,
            body: OtherBody::Json(json),
        }
    }

    /// Creates the data of `resource` from bytes that are not JSON.
    ///
    /// # Examples
    ///
    /// A manufacturer's own Resource that is a block of bytes:
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::{NonJson, OtherBody, OtherData};
    /// use tutti_midi_ci_pe::resource::Custom;
    ///
    /// let dump = NonJson::octet_stream(vec![0x10, 0x20]);
    /// let data = OtherData::binary(Custom::new("X-Dump").unwrap(), dump.clone());
    /// assert_eq!(data.body(), &OtherBody::NonJson(dump));
    /// ```
    #[must_use]
    pub fn binary(resource: impl Into<Other>, binary: NonJson) -> Self {
        Self {
            resource: resource.into(),
            body: OtherBody::NonJson(binary),
        }
    }

    /// Returns the Resource.
    #[must_use]
    pub fn resource(&self) -> &Other {
        &self.resource
    }

    /// Returns the data.
    #[must_use]
    pub fn body(&self) -> &OtherBody {
        &self.body
    }
}

/// The data of one Resource, as a Rust type (M2-103 §8).
///
/// A Get answers with a `Data`, and a Set sends one. There is one variant for each Resource this
/// crate knows.
///
/// # Examples
///
/// [`decode`](Self::decode) reads the JSON of a Resource, and [`to_json`](Self::to_json) writes it.
/// The Mode list is the list of setups a device can be switched between:
///
/// ```
/// use tutti_midi_ci_pe::header::Json;
/// use tutti_midi_ci_pe::property::Data;
/// use tutti_midi_ci_pe::resource::Defined;
///
/// let text = br#"[{"modeId":"single","title":"Single"},{"modeId":"multi","title":"Multi"}]"#;
/// let json = Json::try_from(text.as_slice()).unwrap();
///
/// let data = Data::decode(Defined::ModeList, &json).unwrap();
/// let Data::ModeList(modes) = &data else { panic!("a ModeList") };
/// assert_eq!(modes.as_slice()[1].title.as_str(), "Multi");
/// assert_eq!(data.to_json(), Ok(json));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    /// `ResourceList`: which Resources the device has, and what each allows.
    ResourceList(resource_list::List),
    /// `DeviceInfo`: who made the device and what it is.
    DeviceInfo(device_info::Info),
    /// `ChannelList`: the MIDI Channels (the 16 numbered paths of a connection) in use.
    ChannelList(EntryList<channels::Entry>),
    /// `JSONSchema`: a description of the form some JSON takes.
    JsonSchema(Schema),
    /// `ModeList`: the Modes (setups to switch between) of the device.
    ModeList(EntryList<mode_list::Entry>),
    /// `CurrentMode`: which Mode is in use.
    CurrentMode(ModeId),
    /// `ChannelMode`: whether the device listens on all Channels, and plays one note or several.
    ChannelMode(channel_mode::Mode),
    /// `BasicChannelRx`: the Basic Channel (the device's main Channel) that it receives on.
    BasicChannelRx(MidiChannel),
    /// `BasicChannelTx`: the Basic Channel the device sends on.
    BasicChannelTx(MidiChannel),
    /// `ProgramList`: the Programs (saved sounds) the device offers.
    ProgramList(EntryList<program_list::Entry>),
    /// `LocalOn`: whether the device's own keys play its own sounds.
    LocalOn(bool),
    /// `ExternalSync`: whether the device follows a tempo clock from outside.
    ExternalSync(bool),
    /// `AllCtrlList`: the controllers (knobs, sliders and the like) of every Channel.
    AllCtrlList(EntryList<AllCtrlEntry>),
    /// `ChCtrlList`: the controllers of one Channel.
    ChCtrlList(EntryList<ChCtrlEntry>),
    /// `CtrlMapList`: the names of the values a controller can take.
    CtrlMapList(EntryList<CtrlMapEntry>),
    /// `StateList`: the states (saved sets of all settings) the device offers.
    StateList(EntryList<state::Entry>),
    /// `State`: one such state, to save and to restore.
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

    /// Returns the Resource the data belongs to.
    ///
    /// # Examples
    ///
    /// The variant names the Resource:
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// assert!(Data::ExternalSync(false).resource() == Defined::ExternalSync);
    /// ```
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

    /// Returns the data as JSON.
    ///
    /// # Errors
    ///
    /// Returns the [`NonJson`] the data is, if it is not JSON.
    /// Only [`Data::State`] and [`Data::Other`] can be.
    ///
    /// # Examples
    ///
    /// A switch is JSON, and a binary state is not:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::state::Body;
    ///
    /// assert_eq!(Data::LocalOn(false).to_json(), Ok(Json::Bool(false)));
    ///
    /// let state = Data::State(Body::octet_stream(vec![7, 8]));
    /// assert_eq!(state.to_json().unwrap_err().as_bytes(), [7, 8]);
    /// ```
    pub fn to_json(&self) -> Result<header::Json, &NonJson> {
        match self.parts().1 {
            Content::Typed(value) => Ok(value.to_json()),
            Content::Body(OtherBody::Json(json)) => Ok(json.clone()),
            Content::Body(OtherBody::NonJson(binary)) => Err(binary),
        }
    }

    /// Returns the media type and the bytes to send, before they are encoded.
    ///
    /// The media type (the name of a data format) is `None` for JSON.
    ///
    /// # Examples
    ///
    /// MIDI Channels count from 1 in JSON:
    ///
    /// ```
    /// use tutti_midi1::MidiChannel;
    /// use tutti_midi_ci_pe::property::Data;
    ///
    /// let first = Data::BasicChannelRx(MidiChannel::new(0).unwrap());
    /// assert_eq!(first.to_wire(), (None, b"1".to_vec()));
    /// ```
    #[must_use]
    pub fn to_wire(&self) -> (Option<MediaType>, Vec<u8>) {
        match self.parts().1 {
            Content::Typed(value) => OtherBody::Json(value.to_json()).to_wire(),
            Content::Body(body) => body.to_wire(),
        }
    }

    /// Reads the data of `resource` from JSON.
    ///
    /// A Resource with no Rust type keeps its JSON unchanged, in [`Data::Other`].
    /// Use [`decode_bytes`](Self::decode_bytes) for data as it arrives.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the JSON does not have the form the Resource requires.
    ///
    /// # Examples
    ///
    /// A switch takes `true` or `false`, not a number:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// let on = Data::decode(Defined::LocalOn, &Json::Bool(true));
    /// assert_eq!(on, Ok(Data::LocalOn(true)));
    /// assert!(Data::decode(Defined::LocalOn, &Json::Integer(1)).is_err());
    /// ```
    pub fn decode(
        resource: impl Into<resource::Resource>,
        json: &header::Json,
    ) -> Result<Self, Error> {
        match resource.into() {
            resource::Resource::Defined(standard) => Self::decode_standard(standard, json),
            resource::Resource::Other(untyped) => {
                Ok(Self::Other(OtherData::from_wire(untyped, json.clone())))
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

    /// Reads the data of `resource` from bytes of `media_type`, after any encoding is undone.
    ///
    /// A `media_type` of `None` or `application/json` means JSON.
    /// Other bytes are accepted for State, and for a Resource with no Rust type.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if:
    ///
    /// - the bytes should be JSON and are not,
    /// - the JSON does not have the form the Resource requires, or
    /// - the bytes are not JSON and the Resource has a Rust type other than State's.
    ///
    /// # Examples
    ///
    /// The same bytes, read as JSON and then refused as plain text:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::MediaType;
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// let on = Data::decode_bytes(Defined::LocalOn, None, b"true");
    /// assert_eq!(on, Ok(Data::LocalOn(true)));
    ///
    /// let text = MediaType::try_from("text/plain").unwrap();
    /// assert!(Data::decode_bytes(Defined::LocalOn, Some(&text), b"true").is_err());
    /// ```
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
