use crate::ExpectedJson;
use crate::data::PeData;
use crate::fields::{Fields, ModeId, PeDataError, PeExtensions, PeText, required_text, text};
use crate::kind::StandardResource;
use crate::resource::list::EntryList;
use crate::resource::list::ListEntry;
use tutti_midi_ci::{PeJson, PeObject};

/// A Mode of the device, an entry of ModeList (M2-106 §2.2).
#[derive(Clone, Debug, PartialEq)]
pub struct PeModeEntry {
    /// The id `CurrentMode` carries.
    pub mode_id: ModeId,
    /// The name of the Mode.
    pub title: PeText,
    /// A description, in CommonMark (M2-103 §6.1.3).
    pub description: Option<String>,
    /// The manufacturer-specific properties.
    pub extensions: PeExtensions,
}

impl PeModeEntry {
    /// A Mode with no description.
    #[must_use]
    pub fn new(mode_id: ModeId, title: PeText) -> Self {
        Self {
            mode_id,
            title,
            description: None,
            extensions: PeExtensions::default(),
        }
    }
}

impl ListEntry for PeModeEntry {
    const RESOURCE: StandardResource = StandardResource::ModeList;

    fn wrap(list: EntryList<Self>) -> PeData {
        PeData::ModeList(list)
    }

    fn to_json(&self) -> PeJson {
        let mut o = PeObject::new();
        o.insert("modeId", self.mode_id.as_str().into());
        o.insert("title", self.title.as_str().into());
        if let Some(d) = &self.description {
            o.insert("description", d.as_str().into());
        }
        self.extensions.write(&mut o);
        PeJson::Object(o)
    }

    fn from_json(json: &PeJson) -> Result<Self, PeDataError> {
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
            extensions: f.finish()?,
        })
    }
}
