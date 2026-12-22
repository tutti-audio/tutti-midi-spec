//! The Property Data of the ProgramList Resource, which lists a device's programs (M2-107
//! section 2).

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

/// A Program of a Program Collection, an entry of ProgramList (M2-107 §2.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The name of the Program.
    pub title: property::Text,
    /// The Bank Select and Program Change that recall it, 0-based.
    pub bank_pc: BankPc,
    /// The category that suit it (`category`): any strings, the names of
    /// [`ProgramCategory`] among them (M2-107 §2.2).
    pub category: Vec<String>,
    /// The tags that describe it.
    pub tags: Vec<String>,
    /// Links to Resources about the Program, Actions among them (M2-103 §13.1.1,
    /// Table 69).
    pub links: Vec<links::Link>,
    /// The manufacturer-specific properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Entry {
    /// Creates a Program with no category and no tag.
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
    /// The category of the entry that are among the ones M2-107 Appendix A suggests,
    /// in the entry's order; any other category is the device's own.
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
