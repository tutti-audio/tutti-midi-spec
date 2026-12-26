//! The `ModeList` and `CurrentMode` Resources: the ways a device can be set up, and which is on
//! (M2-106 §2, §3).
//!
//! A *Mode* is a whole setup of a device, such as single-sound or multi-part.
//!
//! # Examples
//!
//! ```
//! use tutti_midi_ci_pe::property::{Data, Text};
//! use tutti_midi_ci_pe::resource::list::EntryList;
//! use tutti_midi_ci_pe::resource::mode_list::{Entry, ModeId};
//!
//! let mode = Entry::new(ModeId::new("multi").unwrap(), Text::new("Multi").unwrap());
//! let json = Data::ModeList(EntryList::from(vec![mode])).to_json().unwrap();
//! assert_eq!(json.encode(), br#"[{"modeId":"multi","title":"Multi"}]"#);
//! ```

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

/// One Mode of the device, an entry of `ModeList` (M2-106 §2.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The id that `CurrentMode` carries (`modeId`).
    pub mode_id: ModeId,
    /// The name of the Mode (`title`).
    pub title: property::Text,
    /// A description in CommonMark, a form of Markdown (M2-103 §6.1.3).
    pub description: Option<String>,
    /// The manufacturer's own properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Entry {
    /// Creates a Mode with no description.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::mode_list::{Entry, ModeId};
    ///
    /// let mode = Entry::new(ModeId::new("multi").unwrap(), Text::new("Multi").unwrap());
    /// assert_eq!(mode.description, None);
    /// ```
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

/// The id of a Mode, 1 to 36 characters (M2-106 §2.2).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::mode_list::ModeId;
///
/// assert_eq!(ModeId::new("multi").unwrap().as_str(), "multi");
/// assert!(ModeId::new("").is_none());
/// ```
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
