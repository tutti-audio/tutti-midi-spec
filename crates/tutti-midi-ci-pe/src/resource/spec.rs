//! What one standard Resource is to [`data::Property`]: its name, the type of its
//! Property Data, and how that data reads from and writes to JSON.
//!
//! A standard Resource is one `Resource` impl. [`data::Property`] is the sum of the
//! data types and consults a Resource only to decode; the rules a Resource has
//! (its name, whether an inquiry needs a `resId`, its defaults) are the rows of
//! [`StandardResource`].

use std::iter;
use std::marker::PhantomData;

use crate::header;

use crate::ExpectedJson;
use crate::data;
use crate::fields;
use crate::kind::StandardResource;
use crate::resource::device_info::{self, Schema};
use crate::resource::links;
use crate::resource::list::{EntryList, ListEntry};
use crate::resource::resource_list;

/// Property Data a standard Resource holds, as the JSON the wire carries.
pub(crate) trait Encode {
    /// The JSON of the data.
    fn to_json(&self) -> header::Json;

    /// The Links the data carries (M2-105 §3.3, §4, M2-107 §2.2).
    fn links(&self) -> Box<dyn Iterator<Item = &links::Link> + '_> {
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
    fn from_json(json: &header::Json) -> Result<Self::Value, fields::DataError>;

    /// The data as a [`data::Property`].
    fn wrap(value: Self::Value) -> data::Property;

    /// Reads the Property Data `json` of the Resource as a [`data::Property`].
    fn decode(json: &header::Json) -> Result<data::Property, fields::DataError> {
        Self::from_json(json).map(Self::wrap)
    }
}

/// The JSON array of a List Resource's data, or the error that names the
/// Resource.
pub(crate) fn items<'a>(
    resource: &str,
    json: &'a header::Json,
) -> Result<&'a [header::Json], fields::DataError> {
    json.as_array().ok_or_else(|| {
        fields::DataError::new(resource, fields::ValueError::WrongType(ExpectedJson::Array))
    })
}

/// A List Resource of the entries `T` (every list Resource but ResourceList).
pub(crate) struct List<T>(PhantomData<T>);

impl<T: ListEntry> Resource for List<T> {
    const NAME: StandardResource = T::RESOURCE;
    type Value = EntryList<T>;

    fn from_json(json: &header::Json) -> Result<EntryList<T>, fields::DataError> {
        EntryList::from_items(items(T::RESOURCE.as_str(), json)?)
    }

    fn wrap(list: EntryList<T>) -> data::Property {
        T::wrap(list)
    }
}

impl<T: ListEntry> Encode for EntryList<T> {
    fn to_json(&self) -> header::Json {
        header::Json::Array(self.as_slice().iter().map(T::to_json).collect())
    }

    fn links(&self) -> Box<dyn Iterator<Item = &links::Link> + '_> {
        Box::new(self.as_slice().iter().flat_map(T::links))
    }
}

/// ResourceList (M2-103 §14).
pub(crate) struct ResourceList;

impl Resource for ResourceList {
    const NAME: StandardResource = StandardResource::ResourceList;
    type Value = resource_list::List;

    fn from_json(json: &header::Json) -> Result<resource_list::List, fields::DataError> {
        resource_list::List::from_items(items(Self::NAME.as_str(), json)?)
    }

    fn wrap(list: resource_list::List) -> data::Property {
        data::Property::ResourceList(list)
    }
}

impl Encode for resource_list::List {
    fn to_json(&self) -> header::Json {
        Self::to_json(self)
    }
}

/// DeviceInfo (M2-105 §3).
pub(crate) struct DeviceInfo;

impl Resource for DeviceInfo {
    const NAME: StandardResource = StandardResource::DeviceInfo;
    type Value = device_info::Info;

    fn from_json(json: &header::Json) -> Result<device_info::Info, fields::DataError> {
        device_info::Info::from_json(json)
    }

    fn wrap(info: device_info::Info) -> data::Property {
        data::Property::DeviceInfo(info)
    }
}

impl Encode for device_info::Info {
    fn to_json(&self) -> header::Json {
        Self::to_json(self)
    }

    fn links(&self) -> Box<dyn Iterator<Item = &links::Link> + '_> {
        Box::new(self.links.iter())
    }
}

/// JSONSchema (M2-105 §5).
pub(crate) struct JsonSchema;

impl Resource for JsonSchema {
    const NAME: StandardResource = StandardResource::JsonSchema;
    type Value = Schema;

    fn from_json(json: &header::Json) -> Result<Schema, fields::DataError> {
        Schema::from_json(json)
    }

    fn wrap(schema: Schema) -> data::Property {
        data::Property::JsonSchema(schema)
    }
}

impl Encode for Schema {
    fn to_json(&self) -> header::Json {
        Self::to_json(self)
    }
}
