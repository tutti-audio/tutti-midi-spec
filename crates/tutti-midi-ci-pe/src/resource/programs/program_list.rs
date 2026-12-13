use crate::ExpectedJson;
use crate::data::PeData;
use crate::fields::{
    Fields, PeBankProgram, PeDataError, PeDataValueError, PeExtensions, PeText, list, required_text,
};
use crate::header::{PeJson, PeObject};
use crate::kind::StandardResource;
use crate::resource::links::PeLink;
use crate::resource::list::EntryList;
use crate::resource::list::ListEntry;
use crate::resource::programs::ProgramCategory;

/// A Program of a Program Collection, an entry of ProgramList (M2-107 §2.2).
#[derive(Clone, Debug, PartialEq)]
pub struct PeProgramEntry {
    /// The name of the Program.
    pub title: PeText,
    /// The Bank Select and Program Change that recall it, 0-based.
    pub bank_program: PeBankProgram,
    /// The categories that suit it (`category`): any strings, the names of
    /// [`ProgramCategory`] among them (M2-107 §2.2).
    pub categories: Vec<String>,
    /// The tags that describe it.
    pub tags: Vec<String>,
    /// Links to Resources about the Program, Actions among them (M2-103 §13.1.1,
    /// Table 69).
    pub links: Vec<PeLink>,
    /// The manufacturer-specific properties.
    pub extensions: PeExtensions,
}

impl PeProgramEntry {
    /// A Program with no category and no tag.
    #[must_use]
    pub fn new(title: PeText, bank_program: PeBankProgram) -> Self {
        Self {
            title,
            bank_program,
            categories: Vec::new(),
            tags: Vec::new(),
            links: Vec::new(),
            extensions: PeExtensions::default(),
        }
    }
}

impl PeProgramEntry {
    /// The categories of the entry that are among the ones M2-107 Appendix A suggests,
    /// in the entry's order; any other category is the device's own.
    pub fn suggested_categories(&self) -> impl Iterator<Item = ProgramCategory> + '_ {
        self.categories
            .iter()
            .filter_map(|c| ProgramCategory::new(c))
    }
}

impl ListEntry for PeProgramEntry {
    const RESOURCE: StandardResource = StandardResource::ProgramList;

    fn wrap(list: EntryList<Self>) -> PeData {
        PeData::ProgramList(list)
    }

    fn links(&self) -> &[PeLink] {
        &self.links
    }

    fn to_json(&self) -> PeJson {
        let mut o = PeObject::new();
        o.insert("title", self.title.as_str().into());
        o.insert("bankPC", self.bank_program.to_json());
        if !self.categories.is_empty() {
            o.insert("category", strings(&self.categories));
        }
        if !self.tags.is_empty() {
            o.insert("tags", strings(&self.tags));
        }
        if !self.links.is_empty() {
            o.insert(
                "links",
                PeJson::Array(self.links.iter().map(PeLink::to_json).collect()),
            );
        }
        self.extensions.write(&mut o);
        PeJson::Object(o)
    }

    fn from_json(json: &PeJson) -> Result<Self, PeDataError> {
        let mut f = Fields::new(json, "ProgramList entry")?;
        let title = required_text(&mut f, "title")?;
        let bank_program = f.required(
            "bankPC",
            ExpectedJson::DataBytes(3),
            PeBankProgram::from_json,
        )?;
        let categories = list(&mut f, "category", string_item)?;
        let tags = list(&mut f, "tags", string_item)?;
        let links = list(&mut f, "links", |j| {
            PeLink::from_json(j).map_err(|e| e.fault)
        })?;
        Ok(Self {
            title,
            bank_program,
            categories,
            tags,
            links,
            extensions: f.finish()?,
        })
    }
}

fn strings(items: &[String]) -> PeJson {
    PeJson::Array(items.iter().map(|s| s.as_str().into()).collect())
}

fn string_item(json: &PeJson) -> Result<String, PeDataValueError> {
    json.as_str()
        .map(str::to_owned)
        .ok_or(PeDataValueError::WrongType(ExpectedJson::String))
}
