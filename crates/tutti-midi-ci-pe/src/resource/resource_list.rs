//! The `ResourceList` Resource: what a device offers and how each thing may be used (M2-103 §14).
//!
//! Each [`Entry`] describes one Resource. A device writes one for each Resource it has, and the
//! [`Initiator`](crate::Initiator) reads them before it asks.
//!
//! # Examples
//!
//! A standard Resource that can also be subscribed to, in a list:
//!
//! ```
//! use tutti_midi_ci_pe::resource::Defined;
//! use tutti_midi_ci_pe::resource::resource_list::{Entry, List};
//!
//! let entry = Entry::standard(Defined::LocalOn).can_subscribe(true).build().unwrap();
//! let list = List::new().with(entry);
//! assert!(list.entry(&Defined::LocalOn).is_some_and(Entry::can_subscribe));
//! ```

use crate::property;
use crate::resource;
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::marker::PhantomData;

use crate::encoding::Mutual;
use crate::header;
use crate::header::{MediaType, ResourceName};
use crate::property::Conflict;
use crate::property::ExpectedJson;
use crate::property::Fields;
use crate::property::ManufacturerSpecific;
use crate::property::list;
use crate::property::text;
use crate::resource::Custom;
use crate::resource::Defined;
use crate::resource::Other;
use crate::resource::Unrecognized;
use crate::resource::links::{self, flag};

mod builder;
mod defaults;
mod list;
mod peer;

pub use builder::*;
pub use defaults::*;
pub use list::*;
use peer::encoding_of;

/// A ResourceList entry that breaks a rule of Property Exchange (M2-103 §14).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum EntryError {
    /// The entry is for ResourceList, which the list never includes (M2-103 §14).
    #[error("ResourceList has no entry for itself")]
    ListsItself,
    /// A received entry changes a fixed property of a standard Resource.
    ///
    /// The properties are `requireResId`, `canPaginate`, `canSet` and `canGet` (M2-103 §14.3).
    #[error("{property} of {resource} is not for an entry to override")]
    NotOverridable {
        /// The Resource.
        resource: String,
        /// The property.
        property: &'static str,
    },
    /// Pages or columns for a Resource that is not a List Resource (M2-103 §14.2.1).
    #[error("{0} is not a List Resource")]
    NotAList(String),
    /// A manufacturer's JSON Resource with a schema that lacks a `title` or a `type` (M2-103
    /// §14.4).
    #[error("the schema of {0} lacks a title or a type")]
    SchemaIncomplete(String),
    /// A `type` in the schema of a Resource whose data is not JSON (M2-103 §14.6).
    #[error("the schema of {0} has a type, and its data is not JSON")]
    SchemaTypedNonJson(String),
    /// Flow Control on Get without `canGet`, or on Set without `canSet`.
    ///
    /// *Flow Control* sends a long message a piece at a time, waiting for the receiver.
    #[error("{0} sets Flow Control for a transaction it does not take")]
    FlowControlWithoutTransaction(String),
    /// An encoding or media type listed twice.
    #[error("{0} is listed twice")]
    Duplicate(String),
    /// A list of encodings or media types with nothing in it.
    #[error("an empty list of {0}")]
    Empty(&'static str),
}

/// What a device says about one Resource it has (M2-103 §14.2).
///
/// It says whether the Resource can be read, set and subscribed to, and how its data is encoded. A
/// property you do not set has the Resource's default (§14.3), and only a changed one is written.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::Defined;
/// use tutti_midi_ci_pe::resource::resource_list::{CanSet, Entry};
///
/// let entry = Entry::standard(Defined::LocalOn).build().unwrap();
/// assert!(entry.can_get());
/// assert_eq!(entry.can_set(), CanSet::Full);
/// assert!(!entry.can_subscribe());
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    resource: resource::Resource,
    can_get: bool,
    fc_on_get: bool,
    can_set: CanSet,
    fc_on_set: bool,
    can_subscribe: bool,
    require_res_id: bool,
    can_paginate: bool,
    media_types: Option<Vec<MediaType>>,
    encodings: Option<Vec<Mutual>>,
    schema: Option<header::Json>,
    columns: Vec<links::Column>,
    manufacturer_specific: ManufacturerSpecific,
}

impl Entry {
    /// Starts an entry for a standard Resource, with every property at its default.
    ///
    /// The spec fixes `canGet`, `canSet`, `requireResId`, `canPaginate` and `schema` for these
    /// (M2-103 §14.3), so this builder has no method for them:
    ///
    /// ```compile_fail,E0599
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::{CanSet, Entry};
    ///
    /// let _ = Entry::standard(Defined::DeviceInfo).can_set(CanSet::Full);
    /// ```
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::{Entry, EntryError};
    ///
    /// assert!(Entry::standard(Defined::DeviceInfo).build().is_ok());
    /// let own_list = Entry::standard(Defined::ResourceList).build();
    /// assert_eq!(own_list, Err(EntryError::ListsItself));
    /// ```
    #[must_use]
    pub fn standard(resource: Defined) -> EntryBuilder<Defined> {
        EntryBuilder::new(Self::with_defaults(resource.into()))
    }

    /// Starts an entry for a manufacturer's Resource, with the schema of its data (M2-103 §14.4).
    ///
    /// # Examples
    ///
    /// The schema needs a `title` and a `type`:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::resource::Custom;
    /// use tutti_midi_ci_pe::resource::resource_list::{Entry, EntryError};
    ///
    /// let name = Custom::new("X-Drawbars").unwrap();
    /// let json = |text: &str| Json::try_from(text.as_bytes()).unwrap();
    /// let good = json(r#"{"title":"Drawbars","type":"array"}"#);
    /// assert!(Entry::custom(name.clone(), good).build().is_ok());
    /// let bad = Entry::custom(name, json(r#"{"title":"Drawbars"}"#)).build();
    /// assert!(matches!(bad, Err(EntryError::SchemaIncomplete(_))));
    /// ```
    #[must_use]
    pub fn custom(name: Custom, schema: header::Json) -> EntryBuilder<Other> {
        let mut entry = Self::with_defaults(resource::Resource::Other(name.into()));
        entry.schema = Some(schema);
        EntryBuilder::new(entry)
    }

    /// Starts an entry for a Resource that is neither standard nor a manufacturer's own.
    ///
    /// Another specification may define it, so you give its `canGet`, `canSet`, `requireResId` and
    /// `canPaginate` yourself. This crate cannot check them.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Unrecognized;
    /// use tutti_midi_ci_pe::resource::resource_list::{CanSet, Entry};
    ///
    /// let name = Unrecognized::new("Tempo").unwrap();
    /// let entry = Entry::untyped(name).can_set(CanSet::Full).build().unwrap();
    /// assert_eq!(entry.can_set(), CanSet::Full);
    /// ```
    #[must_use]
    pub fn untyped(name: Unrecognized) -> EntryBuilder<Other> {
        EntryBuilder::new(Self::with_defaults(resource::Resource::Other(
            Other::Unrecognized(name),
        )))
    }

    /// Returns the entry of `State` with the defaults of M2-111 §3.4.
    ///
    /// It allows Get and a full Set, one state per `resId`, with Mcoded7 (8-bit data packed into
    /// 7-bit) and `application/octet-stream`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::encoding::Mutual;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let entry = Entry::device_state();
    /// assert_eq!(entry.encodings(), [Mutual::Mcoded7]);
    /// assert!(entry.require_res_id());
    /// ```
    #[must_use]
    pub fn device_state() -> Self {
        Self {
            encodings: Some(vec![Mutual::Mcoded7]),
            media_types: Some(vec![MediaType::OCTET_STREAM]),
            ..Self::with_defaults(Defined::State.into())
        }
    }

    /// Starts the entry of `State` with those defaults, to change some of them.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let entry = Entry::device_state_builder().can_subscribe(true).build().unwrap();
    /// assert!(entry.can_subscribe());
    /// ```
    #[must_use]
    pub fn device_state_builder() -> EntryBuilder<Defined> {
        EntryBuilder::new(Self::device_state())
    }

    /// The entry ResourceList would have if it listed itself: Get and nothing
    /// else, in any encoding. No ResourceList holds it; an inquiry for ResourceList
    /// is judged by it (M2-103 §14).
    pub(crate) fn resource_list() -> Self {
        Self {
            encodings: Some(vec![Mutual::Ascii, Mutual::Mcoded7, Mutual::ZlibMcoded7]),
            ..Self::with_defaults(Defined::ResourceList.into())
        }
    }

    /// Returns the entry of `StateList`, which can only be read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// assert_eq!(*Entry::state_list().resource(), Defined::StateList);
    /// ```
    #[must_use]
    pub fn state_list() -> Self {
        Self::with_defaults(Defined::StateList.into())
    }

    pub(crate) fn with_defaults(resource: resource::Resource) -> Self {
        let d = resource.defaults();
        Self {
            can_get: d.can_get,
            fc_on_get: false,
            can_set: d.can_set,
            fc_on_set: false,
            can_subscribe: d.can_subscribe,
            require_res_id: d.require_res_id,
            can_paginate: d.can_paginate,
            media_types: None,
            encodings: None,
            schema: None,
            columns: Vec::new(),
            manufacturer_specific: ManufacturerSpecific::default(),
            resource,
        }
    }

    /// The entry with `canSubscribe` false: what a store of a device with no way
    /// to tell its subscribers declares.
    pub(crate) fn not_subscribable(mut self) -> Self {
        self.can_subscribe = false;
        self
    }

    /// Returns the Resource the entry is for.
    #[must_use]
    pub fn resource(&self) -> &resource::Resource {
        &self.resource
    }

    /// Returns whether the Resource can be read with Get.
    #[must_use]
    pub fn can_get(&self) -> bool {
        self.can_get
    }

    /// Returns whether a Get may use Flow Control.
    #[must_use]
    pub fn fc_on_get(&self) -> bool {
        self.fc_on_get
    }

    /// Returns what Set may do to the Resource.
    #[must_use]
    pub fn can_set(&self) -> CanSet {
        self.can_set
    }

    /// Returns whether a Set must use Flow Control.
    #[must_use]
    pub fn fc_on_set(&self) -> bool {
        self.fc_on_set
    }

    /// Returns whether the Resource can be subscribed to.
    #[must_use]
    pub fn can_subscribe(&self) -> bool {
        self.can_subscribe
    }

    /// Returns whether a request must name an entry with `resId`.
    #[must_use]
    pub fn require_res_id(&self) -> bool {
        self.require_res_id
    }

    /// Returns whether a Get may ask for the list one page at a time.
    #[must_use]
    pub fn can_paginate(&self) -> bool {
        self.can_paginate
    }

    /// Returns the media types of the data: `application/json` unless the entry lists others.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::MediaType;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// assert_eq!(Entry::state_list().media_types(), [MediaType::JSON]);
    /// assert_eq!(Entry::device_state().media_types(), [MediaType::OCTET_STREAM]);
    /// ```
    #[must_use]
    pub fn media_types(&self) -> &[MediaType] {
        const UNLISTED: &[MediaType] = &[MediaType::JSON];
        self.media_types.as_deref().unwrap_or(UNLISTED)
    }

    /// Returns how the data may be encoded: ASCII unless the entry lists others.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::encoding::Mutual;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// assert_eq!(Entry::state_list().encodings(), [Mutual::Ascii]);
    /// ```
    #[must_use]
    pub fn encodings(&self) -> &[Mutual] {
        self.encodings.as_deref().unwrap_or(&[Mutual::Ascii])
    }

    /// Returns the JSON Schema, if the entry gives one.
    #[must_use]
    pub fn schema(&self) -> Option<&header::Json> {
        self.schema.as_ref()
    }

    /// Returns the columns of a List Resource.
    #[must_use]
    pub fn columns(&self) -> &[links::Column] {
        &self.columns
    }

    /// Returns the manufacturer's own properties.
    #[must_use]
    pub fn manufacturer_specific(&self) -> &ManufacturerSpecific {
        &self.manufacturer_specific
    }

    pub(crate) fn to_json(&self) -> header::Json {
        let d = self.resource.defaults();
        let mut o = header::Object::new();
        o.insert("resource", self.resource.as_str().into());
        let flag_if = |o: &mut header::Object, name: &str, value: bool, default: bool| {
            if value != default {
                o.insert(name, header::Json::Bool(value));
            }
        };
        flag_if(&mut o, "canGet", self.can_get, d.can_get);
        flag_if(&mut o, "fcOnGet", self.fc_on_get, false);
        if self.can_set != d.can_set {
            o.insert("canSet", self.can_set.as_str().into());
        }
        flag_if(&mut o, "fcOnSet", self.fc_on_set, false);
        flag_if(&mut o, "canSubscribe", self.can_subscribe, d.can_subscribe);
        flag_if(
            &mut o,
            "requireResId",
            self.require_res_id,
            d.require_res_id,
        );
        flag_if(&mut o, "canPaginate", self.can_paginate, d.can_paginate);
        if let Some(types) = &self.media_types {
            o.insert(
                "mediaTypes",
                header::Json::Array(types.iter().map(|m| m.as_str().into()).collect()),
            );
        }
        if let Some(encodings) = &self.encodings {
            o.insert(
                "encodings",
                header::Json::Array(encodings.iter().map(|e| e.as_str().into()).collect()),
            );
        }
        if let Some(schema) = &self.schema {
            o.insert("schema", schema.clone());
        }
        if !self.columns.is_empty() {
            o.insert(
                "columns",
                header::Json::Array(self.columns.iter().map(links::Column::to_json).collect()),
            );
        }
        self.manufacturer_specific.write(&mut o);
        header::Json::Object(o)
    }

    pub(crate) fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        let mut f = Fields::new(json, "resource entry")?;
        let name = f
            .required("resource", ExpectedJson::String, text)?
            .to_owned();
        let resource = ResourceName::try_from(name)
            .map(|n| resource::Resource::from_name(&n))
            .map_err(|e| f.invalid("resource", e))?;
        let defaults = Self::with_defaults(resource);
        let mut entry = Self {
            can_get: flag(&mut f, "canGet", defaults.can_get)?,
            can_set: f
                .optional("canSet", ExpectedJson::String, text)?
                .map(|t| CanSet::try_from(t).map_err(|e| f.invalid("canSet", e)))
                .transpose()?
                .unwrap_or(defaults.can_set),
            fc_on_get: flag(&mut f, "fcOnGet", false)?,
            fc_on_set: flag(&mut f, "fcOnSet", false)?,
            can_subscribe: flag(&mut f, "canSubscribe", defaults.can_subscribe)?,
            require_res_id: flag(&mut f, "requireResId", defaults.require_res_id)?,
            can_paginate: flag(&mut f, "canPaginate", defaults.can_paginate)?,
            ..defaults
        };
        let types = list(&mut f, "mediaTypes", |j| {
            let text = j
                .as_str()
                .ok_or(property::ValueError::WrongType(ExpectedJson::String))?;
            MediaType::try_from(text).map_err(|e| property::ValueError::NotValid(e.into()))
        })?;
        if !types.is_empty() {
            entry.media_types = Some(types);
        }
        let encodings = list(&mut f, "encodings", |j| {
            let text = j
                .as_str()
                .ok_or(property::ValueError::WrongType(ExpectedJson::String))?;
            encoding_of(text).map_err(|e| property::ValueError::NotValid(e.into()))
        })?;
        if !encodings.is_empty() {
            entry.encodings = Some(encodings);
        }
        entry.schema = f.optional("schema", ExpectedJson::Object, |j| {
            j.as_object().map(|_| j.clone())
        })?;
        let columns = list(&mut f, "columns", |j| {
            links::Column::from_json(j).map_err(|e| e.fault)
        })?;
        entry.columns = columns;
        entry.received().map_err(|(e, field)| f.invalid(field, e))?;
        entry.manufacturer_specific = f.finish()?;
        Ok(entry)
    }
}

#[cfg(test)]
mod tests;
