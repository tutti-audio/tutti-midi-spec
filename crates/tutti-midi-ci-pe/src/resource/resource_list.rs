//! ResourceList (M2-103 §14): the entries that say how each Resource of a device
//! can be used.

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

/// A ResourceList entry that the rules of Property Exchange refuse (M2-103 §14).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum EntryError {
    /// The ResourceList does not list itself (M2-103 §14).
    #[error("ResourceList has no entry for itself")]
    ListsItself,
    /// An entry a peer sent declares other than the defaults of a standard
    /// Resource for `requireResId`, `canPaginate`, `canSet` or `canGet`
    /// (M2-103 §14.3).
    #[error("{property} of {resource} is not for an entry to override")]
    NotOverridable {
        /// The Resource.
        resource: String,
        /// The property.
        property: &'static str,
    },
    /// Only a List Resource paginates and has columns (M2-103 §14.2.1).
    #[error("{0} is not a List Resource")]
    NotAList(String),
    /// A manufacturer-specific JSON Resource gives a schema with at least a
    /// `title` and a `type` (M2-103 §14.4).
    #[error("the schema of {0} lacks a title or a type")]
    SchemaIncomplete(String),
    /// The schema of a Resource that is not JSON has a `type` (M2-103 §14.6).
    #[error("the schema of {0} has a type, and its data is not JSON")]
    SchemaTypedNonJson(String),
    /// Flow Control on Get needs `canGet`, and on Set needs `canSet`.
    #[error("{0} sets Flow Control for a transaction it does not take")]
    FlowControlWithoutTransaction(String),
    /// An encoding or a media type listed twice.
    #[error("{0} is listed twice")]
    Duplicate(String),
    /// A list of encodings or of media types with nothing in it.
    #[error("an empty list of {0}")]
    Empty(&'static str),
}

/// What a device says of one Resource it has: how it is read, set and
/// subscribed to, and how its Property Data is encoded (M2-103 §14.2). A
/// property not given has the default of the Resource (§14.3), and only a
/// property that differs is written.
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
    /// A builder of the entry for the standard Resource `resource`, every
    /// property its default. A standard Resource's entry declares none of
    /// `canGet`, `canSet`, `requireResId`, `canPaginate` and `schema`
    /// (M2-103 §14.3), so the builder has no setter for them:
    ///
    /// ```compile_fail,E0599
    /// use tutti_midi_ci_pe::{CanSet, Entry, Defined};
    ///
    /// let _ = Entry::standard(Defined::DeviceInfo).can_set(CanSet::Full);
    /// ```
    #[must_use]
    pub fn standard(resource: Defined) -> EntryBuilder<Defined> {
        EntryBuilder::new(Self::bare(resource.into()))
    }

    /// A builder of the entry for the manufacturer-specific Resource `name`,
    /// with its `schema` (M2-103 §14.4).
    #[must_use]
    pub fn custom(name: Custom, schema: header::Json) -> EntryBuilder<Other> {
        let mut entry = Self::bare(resource::Resource::Other(name.into()));
        entry.schema = Some(schema);
        EntryBuilder::new(entry)
    }

    /// A builder of the entry for the Resource `name`, which no standard
    /// Resource and no manufacturer has. A companion specification may define
    /// it, so the entry says its own `canGet`, `canSet`, `requireResId` and
    /// `canPaginate`, which this crate cannot check.
    #[must_use]
    pub fn untyped(name: Unrecognized) -> EntryBuilder<Other> {
        EntryBuilder::new(Self::bare(resource::Resource::Other(Other::Unrecognized(
            name,
        ))))
    }

    /// The entry of State with the defaults M2-111 §3.4 gives: Get and a Full Set,
    /// one state to each `resId`, Mcoded7 and `application/octet-stream`.
    #[must_use]
    pub fn device_state() -> Self {
        Self {
            encodings: Some(vec![Mutual::Mcoded7]),
            media_types: Some(vec![MediaType::OCTET_STREAM]),
            ..Self::bare(Defined::State.into())
        }
    }

    /// The builder of the entry of State, with those defaults.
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
            ..Self::bare(Defined::ResourceList.into())
        }
    }

    /// The entry of StateList.
    #[must_use]
    pub fn state_list() -> Self {
        Self::bare(Defined::StateList.into())
    }

    fn bare(resource: resource::Resource) -> Self {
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

    /// Returns what Set may do to the Resource (see [`CanSet`]).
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

    /// Returns whether an inquiry must name an entry with `resId`.
    #[must_use]
    pub fn require_res_id(&self) -> bool {
        self.require_res_id
    }

    /// Returns whether a Get may page the List Resource.
    #[must_use]
    pub fn can_paginate(&self) -> bool {
        self.can_paginate
    }

    /// The media types of the Property Data: `application/json` unless the
    /// entry lists others.
    #[must_use]
    pub fn media_types(&self) -> &[MediaType] {
        const UNLISTED: &[MediaType] = &[MediaType::JSON];
        self.media_types.as_deref().unwrap_or(UNLISTED)
    }

    /// The encodings of the Property Data: ASCII unless the entry lists others.
    #[must_use]
    pub fn encodings(&self) -> &[Mutual] {
        self.encodings.as_deref().unwrap_or(&[Mutual::Ascii])
    }

    /// The JSON Schema, when the entry gives one.
    #[must_use]
    pub fn schema(&self) -> Option<&header::Json> {
        self.schema.as_ref()
    }

    /// The Columns of a List Resource.
    #[must_use]
    pub fn columns(&self) -> &[links::Column] {
        &self.columns
    }

    /// The manufacturer-specific properties.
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
        let defaults = Self::bare(resource);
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
