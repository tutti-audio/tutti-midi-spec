//! What one standard Resource is to [`PeData`]: its name, the type of its
//! Property Data, and how that data reads from and writes to JSON.
//!
//! A standard Resource is one [`Resource`] impl. [`PeData`] is the sum of the
//! data types and consults a Resource only to decode; the rules a Resource has
//! (its name, whether an inquiry needs a `resId`, its defaults) are the rows of
//! [`StandardResource`].

use std::iter;
use std::marker::PhantomData;

use crate::header::PeJson;

use crate::ExpectedJson;
use crate::data::PeData;
use crate::fields::{PeDataError, PeDataValueError};
use crate::kind::StandardResource;
use crate::resource::device_info::{PeDeviceInfo, PeJsonSchema};
use crate::resource::links::PeLink;
use crate::resource::list::{EntryList, ListEntry};
use crate::resource::resource_list::PeResourceList;

/// Property Data a standard Resource holds, as the JSON the wire carries.
pub(crate) trait Encode {
    /// The JSON of the data.
    fn to_json(&self) -> PeJson;

    /// The Links the data carries (M2-105 §3.3, §4, M2-107 §2.2).
    fn links(&self) -> Box<dyn Iterator<Item = &PeLink> + '_> {
        Box::new(iter::empty())
    }
}

/// One standard Resource whose Property Data is JSON: the one row of it.
pub(crate) trait Resource {
    /// The Resource.
    const NAME: StandardResource;

    /// The type of its Property Data.
    type Value: Encode;

    /// Reads the Property Data.
    fn from_json(json: &PeJson) -> Result<Self::Value, PeDataError>;

    /// The data as a [`PeData`].
    fn wrap(value: Self::Value) -> PeData;

    /// Reads the Property Data `json` of the Resource as a [`PeData`].
    fn decode(json: &PeJson) -> Result<PeData, PeDataError> {
        Self::from_json(json).map(Self::wrap)
    }
}

/// The JSON array of a List Resource's data, or the error that names the
/// Resource.
pub(crate) fn items<'a>(resource: &str, json: &'a PeJson) -> Result<&'a [PeJson], PeDataError> {
    json.as_array()
        .ok_or_else(|| PeDataError::new(resource, PeDataValueError::WrongType(ExpectedJson::Array)))
}

/// A List Resource of the entries `T` (every list Resource but ResourceList).
pub(crate) struct List<T>(PhantomData<T>);

impl<T: ListEntry> Resource for List<T> {
    const NAME: StandardResource = T::RESOURCE;
    type Value = EntryList<T>;

    fn from_json(json: &PeJson) -> Result<EntryList<T>, PeDataError> {
        EntryList::from_items(items(T::RESOURCE.as_str(), json)?)
    }

    fn wrap(list: EntryList<T>) -> PeData {
        T::wrap(list)
    }
}

impl<T: ListEntry> Encode for EntryList<T> {
    fn to_json(&self) -> PeJson {
        PeJson::Array(self.as_slice().iter().map(T::to_json).collect())
    }

    fn links(&self) -> Box<dyn Iterator<Item = &PeLink> + '_> {
        Box::new(self.as_slice().iter().flat_map(T::links))
    }
}

/// ResourceList (M2-103 §14).
pub(crate) struct ResourceList;

impl Resource for ResourceList {
    const NAME: StandardResource = StandardResource::ResourceList;
    type Value = PeResourceList;

    fn from_json(json: &PeJson) -> Result<PeResourceList, PeDataError> {
        PeResourceList::from_items(items(Self::NAME.as_str(), json)?)
    }

    fn wrap(list: PeResourceList) -> PeData {
        PeData::ResourceList(list)
    }
}

impl Encode for PeResourceList {
    fn to_json(&self) -> PeJson {
        Self::to_json(self)
    }
}

/// DeviceInfo (M2-105 §3).
pub(crate) struct DeviceInfo;

impl Resource for DeviceInfo {
    const NAME: StandardResource = StandardResource::DeviceInfo;
    type Value = PeDeviceInfo;

    fn from_json(json: &PeJson) -> Result<PeDeviceInfo, PeDataError> {
        PeDeviceInfo::from_json(json)
    }

    fn wrap(info: PeDeviceInfo) -> PeData {
        PeData::DeviceInfo(info)
    }
}

impl Encode for PeDeviceInfo {
    fn to_json(&self) -> PeJson {
        Self::to_json(self)
    }

    fn links(&self) -> Box<dyn Iterator<Item = &PeLink> + '_> {
        Box::new(self.links.iter())
    }
}

/// JSONSchema (M2-105 §5).
pub(crate) struct JsonSchema;

impl Resource for JsonSchema {
    const NAME: StandardResource = StandardResource::JsonSchema;
    type Value = PeJsonSchema;

    fn from_json(json: &PeJson) -> Result<PeJsonSchema, PeDataError> {
        PeJsonSchema::from_json(json)
    }

    fn wrap(schema: PeJsonSchema) -> PeData {
        PeData::JsonSchema(schema)
    }
}

impl Encode for PeJsonSchema {
    fn to_json(&self) -> PeJson {
        Self::to_json(self)
    }
}
