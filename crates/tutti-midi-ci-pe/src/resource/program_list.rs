//! The `ProgramList` Resource: the sounds a device can be switched to (M2-107 §2).
//!
//! A *Program* is one stored sound. MIDI recalls it with a Bank Select and a Program Change.
//!
//! # Examples
//!
//! Reading a list from its JSON:
//!
//! ```
//! use tutti_midi_ci_pe::header::Json;
//! use tutti_midi_ci_pe::property::Data;
//! use tutti_midi_ci_pe::resource::Defined;
//!
//! let text = br#"[{"title":"Grand","bankPC":[0,0,0],"category":["Piano"]}]"#;
//! let json = Json::try_from(text.as_slice()).unwrap();
//! let Data::ProgramList(list) = Data::decode(Defined::ProgramList, &json).unwrap() else {
//!     unreachable!()
//! };
//! assert_eq!(list.as_slice()[0].title.as_str(), "Grand");
//! ```

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
mod category;

pub use category::*;

use crate::header;
use crate::property;
use crate::property::ExpectedJson;
use crate::property::Fields;
use crate::property::ManufacturerSpecific;
use crate::property::list;
use crate::property::required_text;
use crate::resource::Defined;
use crate::resource::channels::BankPc;
use crate::resource::links;
use crate::resource::list::EntryList;
use crate::resource::list::ListEntry;

/// One Program of a collection, an entry of `ProgramList` (M2-107 §2.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The name of the Program (`title`).
    pub title: property::Text,
    /// The Bank Select and Program Change that recall it, counted from 0 (`bankPC`).
    pub bank_pc: BankPc,
    /// The categories it suits (`category`).
    ///
    /// Any strings are allowed, [`ProgramCategory`] names among them (M2-107 §2.2).
    pub category: Vec<String>,
    /// Words that describe it (`tags`).
    pub tags: Vec<String>,
    /// Links to Resources about the Program, actions among them (M2-103 §13.1.1, Table 69).
    pub links: Vec<links::Link>,
    /// The manufacturer's own properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Entry {
    /// Creates a Program with no category, tag or Link.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::channels::BankPc;
    /// use tutti_midi_ci_pe::resource::program_list::Entry;
    /// use tutti_ump::midi2::Bank;
    ///
    /// let zero = U7::new(0).unwrap();
    /// let bank_pc = BankPc { bank: Bank { msb: zero, lsb: zero }, program: zero };
    /// let program = Entry::new(Text::new("Grand").unwrap(), bank_pc);
    /// assert!(program.category.is_empty() && program.tags.is_empty());
    /// ```
    #[must_use]
    pub fn new(title: property::Text, bank_pc: BankPc) -> Self {
        Self {
            title,
            bank_pc,
            category: Vec::new(),
            tags: Vec::new(),
            links: Vec::new(),
            manufacturer_specific: ManufacturerSpecific::default(),
        }
    }
}

impl Entry {
    /// Returns the categories that are among those M2-107 Appendix A suggests, in the entry's
    /// order.
    ///
    /// Other categories are the device's own and are skipped.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::channels::BankPc;
    /// use tutti_midi_ci_pe::resource::program_list::{Entry, ProgramCategory};
    /// use tutti_ump::midi2::Bank;
    ///
    /// let zero = U7::new(0).unwrap();
    /// let bank_pc = BankPc { bank: Bank { msb: zero, lsb: zero }, program: zero };
    /// let mut program = Entry::new(Text::new("Grand").unwrap(), bank_pc);
    /// program.category = vec!["Piano".into(), "Mellow".into()];
    /// assert!(program.suggested_categories().eq([ProgramCategory::Piano]));
    /// ```
    pub fn suggested_categories(&self) -> impl Iterator<Item = ProgramCategory> + '_ {
        self.category.iter().filter_map(|c| ProgramCategory::new(c))
    }
}

impl ListEntry for Entry {
    const RESOURCE: Defined = Defined::ProgramList;

    fn wrap(list: EntryList<Self>) -> property::Data {
        property::Data::ProgramList(list)
    }

    fn links(&self) -> &[links::Link] {
        &self.links
    }

    fn to_json(&self) -> header::Json {
        let mut o = header::Object::new();
        o.insert("title", self.title.as_str().into());
        o.insert("bankPC", self.bank_pc.to_json());
        if !self.category.is_empty() {
            o.insert("category", strings(&self.category));
        }
        if !self.tags.is_empty() {
            o.insert("tags", strings(&self.tags));
        }
        if !self.links.is_empty() {
            o.insert(
                "links",
                header::Json::Array(self.links.iter().map(links::Link::to_json).collect()),
            );
        }
        self.manufacturer_specific.write(&mut o);
        header::Json::Object(o)
    }

    fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        let mut f = Fields::new(json, "ProgramList entry")?;
        let title = required_text(&mut f, "title")?;
        let bank_pc = f.required("bankPC", ExpectedJson::DataBytes(3), BankPc::from_json)?;
        let category = list(&mut f, "category", string_item)?;
        let tags = list(&mut f, "tags", string_item)?;
        let links = list(&mut f, "links", |j| {
            links::Link::from_json(j).map_err(|e| e.fault)
        })?;
        Ok(Self {
            title,
            bank_pc,
            category,
            tags,
            links,
            manufacturer_specific: f.finish()?,
        })
    }
}

fn strings(items: &[String]) -> header::Json {
    header::Json::Array(items.iter().map(|s| s.as_str().into()).collect())
}

fn string_item(json: &header::Json) -> Result<String, property::ValueError> {
    json.as_str()
        .map(str::to_owned)
        .ok_or(property::ValueError::WrongType(ExpectedJson::String))
}

#[cfg(test)]
mod tests;
