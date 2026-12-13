use super::{control_value, control_value_json};
use tutti_ump::channel_voice::ControlValue;

use crate::ExpectedJson;
use crate::data::PeData;
use crate::fields::{Fields, PeDataError, PeText, required_text};
use crate::kind::StandardResource;
use crate::resource::list::{EntryList, ListEntry};
use tutti_midi_ci::{PeJson, PeObject};

/// A named value of a controller, an entry of CtrlMapList (M2-117 §4, Table 19).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PeCtrlMapEntry {
    /// The unsigned 32-bit value.
    pub value: ControlValue,
    /// The name of the value.
    pub title: PeText,
}

impl ListEntry for PeCtrlMapEntry {
    const RESOURCE: StandardResource = StandardResource::CtrlMapList;

    fn wrap(list: EntryList<Self>) -> PeData {
        PeData::CtrlMapList(list)
    }

    fn to_json(&self) -> PeJson {
        let mut o = PeObject::new();
        o.insert("value", control_value_json(self.value));
        o.insert("title", self.title.as_str().into());
        PeJson::Object(o)
    }

    fn from_json(json: &PeJson) -> Result<Self, PeDataError> {
        let mut f = Fields::new(json, "CtrlMapList entry")?;
        let value = f.required("value", ExpectedJson::Unsigned32, control_value)?;
        let title = required_text(&mut f, "title")?;
        f.finish()?;
        Ok(Self { value, title })
    }
}
