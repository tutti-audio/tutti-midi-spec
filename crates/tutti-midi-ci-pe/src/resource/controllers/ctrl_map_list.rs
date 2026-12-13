use super::{control_value, control_value_json};
use tutti_ump::channel_voice::ControlValue;

use crate::ExpectedJson;
use crate::data;
use crate::fields::{self, Fields, required_text};
use crate::header;
use crate::kind::StandardResource;
use crate::resource::list::{EntryList, ListEntry};

/// A named value of a controller, an entry of CtrlMapList (M2-117 §4, Table 19).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CtrlMapEntry {
    /// The unsigned 32-bit value.
    pub value: ControlValue,
    /// The name of the value.
    pub title: fields::Text,
}

impl ListEntry for CtrlMapEntry {
    const RESOURCE: StandardResource = StandardResource::CtrlMapList;

    fn wrap(list: EntryList<Self>) -> data::Property {
        data::Property::CtrlMapList(list)
    }

    fn to_json(&self) -> header::Json {
        let mut o = header::Object::new();
        o.insert("value", control_value_json(self.value));
        o.insert("title", self.title.as_str().into());
        header::Json::Object(o)
    }

    fn from_json(json: &header::Json) -> Result<Self, fields::DataError> {
        let mut f = Fields::new(json, "CtrlMapList entry")?;
        let value = f.required("value", ExpectedJson::Unsigned32, control_value)?;
        let title = required_text(&mut f, "title")?;
        f.finish()?;
        Ok(Self { value, title })
    }
}
