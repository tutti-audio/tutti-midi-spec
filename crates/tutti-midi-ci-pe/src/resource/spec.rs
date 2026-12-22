//! Internal: how each standard Resource's Property Data reads from and writes to JSON. The module
//! has no public items.

use alloc::boxed::Box;
use core::iter;
use core::marker::PhantomData;

use crate::header;

use crate::property;
use crate::property::ExpectedJson;

use crate::resource::Defined;
use crate::resource::device_info;
use crate::resource::json_schema::Schema;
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
    const NAME: Defined;

    /// The type of its Property Data.
    type Value: Encode;

    /// Reads the Property Data.
    fn from_json(json: &header::Json) -> Result<Self::Value, property::Error>;

    /// The data as a [`property::Data`].
    fn wrap(value: Self::Value) -> property::Data;

    /// Reads the Property Data `json` of the Resource as a [`property::Data`].
    fn decode(json: &header::Json) -> Result<property::Data, property::Error> {
        Self::from_json(json).map(Self::wrap)
    }
}

/// The JSON array of a List Resource's data, or the error that names the
/// Resource.
pub(crate) fn items<'a>(
    resource: &str,
    json: &'a header::Json,
) -> Result<&'a [header::Json], property::Error> {
    json.as_array().ok_or_else(|| {
        property::Error::new(
            resource,
            property::ValueError::WrongType(ExpectedJson::Array),
        )
    })
}

/// A List Resource of the entries `T` (every list Resource but ResourceList).
pub(crate) struct List<T>(PhantomData<T>);

impl<T: ListEntry> Resource for List<T> {
    const NAME: Defined = T::RESOURCE;
    type Value = EntryList<T>;

    fn from_json(json: &header::Json) -> Result<EntryList<T>, property::Error> {
        EntryList::from_items(items(T::RESOURCE.as_str(), json)?)
    }

    fn wrap(list: EntryList<T>) -> property::Data {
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
    const NAME: Defined = Defined::ResourceList;
    type Value = resource_list::List;

    fn from_json(json: &header::Json) -> Result<resource_list::List, property::Error> {
        resource_list::List::from_items(items(Self::NAME.as_str(), json)?)
    }

    fn wrap(list: resource_list::List) -> property::Data {
        property::Data::ResourceList(list)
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
    const NAME: Defined = Defined::DeviceInfo;
    type Value = device_info::Info;

    fn from_json(json: &header::Json) -> Result<device_info::Info, property::Error> {
        device_info::Info::from_json(json)
    }

    fn wrap(info: device_info::Info) -> property::Data {
        property::Data::DeviceInfo(info)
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
    const NAME: Defined = Defined::JsonSchema;
    type Value = Schema;

    fn from_json(json: &header::Json) -> Result<Schema, property::Error> {
        Schema::from_json(json)
    }

    fn wrap(schema: Schema) -> property::Data {
        property::Data::JsonSchema(schema)
    }
}

impl Encode for Schema {
    fn to_json(&self) -> header::Json {
        Self::to_json(self)
    }
}
