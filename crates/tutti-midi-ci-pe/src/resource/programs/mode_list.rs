use crate::ExpectedJson;
use crate::data;
use crate::fields::{self, Fields, ManufacturerSpecific, ModeId, required_text, text};
use crate::header;
use crate::kind::StandardResource;
use crate::resource::list::EntryList;
use crate::resource::list::ListEntry;

/// A Mode of the device, an entry of ModeList (M2-106 §2.2).
#[derive(Clone, Debug, PartialEq)]
pub struct ModeEntry {
    /// The id `CurrentMode` carries.
    pub mode_id: ModeId,
    /// The name of the Mode.
    pub title: fields::Text,
    /// A description, in CommonMark (M2-103 §6.1.3).
    pub description: Option<String>,
    /// The manufacturer-specific properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl ModeEntry {
    /// Creates a Mode with no description.
    #[must_use]
    pub fn new(mode_id: ModeId, title: fields::Text) -> Self {
        Self {
            mode_id,
            title,
            description: None,
            manufacturer_specific: ManufacturerSpecific::default(),
        }
    }
}

impl ListEntry for ModeEntry {
    const RESOURCE: StandardResource = StandardResource::ModeList;

    fn wrap(list: EntryList<Self>) -> data::Property {
        data::Property::ModeList(list)
    }

    fn to_json(&self) -> header::Json {
        let mut o = header::Object::new();
        o.insert("modeId", self.mode_id.as_str().into());
        o.insert("title", self.title.as_str().into());
        if let Some(d) = &self.description {
            o.insert("description", d.as_str().into());
        }
        self.manufacturer_specific.write(&mut o);
        header::Json::Object(o)
    }

    fn from_json(json: &header::Json) -> Result<Self, fields::DataError> {
        let mut f = Fields::new(json, "ModeList entry")?;
        let id = f.required("modeId", ExpectedJson::String, text)?.to_owned();
        let mode_id = ModeId::try_from(id).map_err(|e| f.invalid("modeId", e))?;
        let title = required_text(&mut f, "title")?;
        let description = f.optional("description", ExpectedJson::String, |j| {
            text(j).map(str::to_owned)
        })?;
        Ok(Self {
            mode_id,
            title,
            description,
            manufacturer_specific: f.finish()?,
        })
    }
}
