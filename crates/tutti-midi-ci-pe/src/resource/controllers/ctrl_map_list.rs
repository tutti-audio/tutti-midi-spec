use super::{control_value, control_value_json};
use tutti_ump::midi2::ControlValue;

use crate::header;
use crate::property;
use crate::property::ExpectedJson;
use crate::property::Fields;
use crate::property::required_text;
use crate::resource::Defined;
use crate::resource::list::{EntryList, ListEntry};

/// A name for one value of a controller, an entry of `CtrlMapList` (M2-117 §4, Table 19).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::property::{Data, Text};
/// use tutti_midi_ci_pe::resource::controllers::CtrlMapEntry;
/// use tutti_midi_ci_pe::resource::list::EntryList;
/// use tutti_ump::midi2::ControlValue;
///
/// let saw = CtrlMapEntry { value: ControlValue::MIN, title: Text::new("Saw").unwrap() };
/// let json = Data::CtrlMapList(EntryList::from(vec![saw])).to_json().unwrap();
/// assert_eq!(json.encode(), br#"[{"value":0,"title":"Saw"}]"#);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CtrlMapEntry {
    /// The value, an unsigned 32-bit number (`value`).
    pub value: ControlValue,
    /// Its name (`title`).
    pub title: property::Text,
}

impl ListEntry for CtrlMapEntry {
    const RESOURCE: Defined = Defined::CtrlMapList;

    fn wrap(list: EntryList<Self>) -> property::Data {
        property::Data::CtrlMapList(list)
    }

    fn to_json(&self) -> header::Json {
        let mut o = header::Object::new();
        o.insert("value", control_value_json(self.value));
        o.insert("title", self.title.as_str().into());
        header::Json::Object(o)
    }

    fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        let mut f = Fields::new(json, "CtrlMapList entry")?;
        let value = f.required("value", ExpectedJson::Unsigned32, control_value)?;
        let title = required_text(&mut f, "title")?;
        f.finish()?;
        Ok(Self { value, title })
    }
}
