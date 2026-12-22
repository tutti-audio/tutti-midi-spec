//! The Property Data of the ModeList Resource, which lists a device's modes (M2-106 section 2), and
//! of the CurrentMode Resource (M2-106 section 3).

use crate::header;
use crate::property;
use crate::property::ExpectedJson;
use crate::property::Fields;
use crate::property::ManufacturerSpecific;
use crate::property::required_text;
use crate::property::text;
use crate::resource::Defined;
use crate::resource::list::EntryList;
use crate::resource::list::ListEntry;
use alloc::borrow::ToOwned;
use alloc::string::String;
use tutti_midi_derive::CheckedText;

/// A Mode of the device, an entry of ModeList (M2-106 §2.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The id `CurrentMode` carries.
    pub mode_id: ModeId,
    /// The name of the Mode.
    pub title: property::Text,
    /// A description, in CommonMark (M2-103 §6.1.3).
    pub description: Option<String>,
    /// The manufacturer-specific properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Entry {
    /// Creates a Mode with no description.
    #[must_use]
    pub fn new(mode_id: ModeId, title: property::Text) -> Self {
        Self {
            mode_id,
            title,
            description: None,
            manufacturer_specific: ManufacturerSpecific::default(),
        }
    }
}

impl ListEntry for Entry {
    const RESOURCE: Defined = Defined::ModeList;

    fn wrap(list: EntryList<Self>) -> property::Data {
        property::Data::ModeList(list)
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

    fn from_json(json: &header::Json) -> Result<Self, property::Error> {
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

/// The identifier of a Mode: 1 to 36 characters (M2-106 §2.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = header::TextError, check = |t| crate::property::chars_between(t, 36))]
pub struct ModeId(String);

#[cfg(test)]
mod tests;
