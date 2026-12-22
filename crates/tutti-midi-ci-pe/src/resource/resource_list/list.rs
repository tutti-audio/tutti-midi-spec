use super::*;
use crate::property;
use crate::resource;
use alloc::vec::Vec;

/// The Property Data of ResourceList: an entry for each Resource of the device,
/// not counting ResourceList (M2-103 §14).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List(Vec<Entry>);

impl<'a> IntoIterator for &'a List {
    type Item = &'a Entry;
    type IntoIter = core::slice::Iter<'a, Entry>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl IntoIterator for List {
    type Item = Entry;
    type IntoIter = alloc::vec::IntoIter<Entry>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl List {
    /// A list with no entry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an entry, replacing the one for the same Resource.
    #[must_use]
    pub fn with(mut self, entry: Entry) -> Self {
        match self.0.iter_mut().find(|e| e.resource == entry.resource) {
            Some(old) => *old = entry,
            None => self.0.push(entry),
        }
        self
    }

    /// The entries, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[Entry] {
        &self.0
    }

    /// The entry for `resource`.
    #[must_use]
    pub fn entry<R>(&self, resource: &R) -> Option<&Entry>
    where
        resource::Resource: PartialEq<R>,
    {
        self.0.iter().find(|e| e.resource == *resource)
    }

    pub(crate) fn to_json(&self) -> header::Json {
        header::Json::Array(self.0.iter().map(Entry::to_json).collect())
    }

    pub(crate) fn from_items(items: &[header::Json]) -> Result<Self, property::Error> {
        let mut out = Self::new();
        for item in items {
            let entry = Entry::from_json(item)?;
            if out.entry(&entry.resource).is_some() {
                return Err(property::Error::new(
                    entry.resource.as_str(),
                    property::ValueError::Conflicts(Conflict::DuplicateEntry),
                ));
            }
            if entry.resource == Defined::ResourceList {
                return Err(property::Error::new(
                    "ResourceList",
                    property::ValueError::NotValid(EntryError::ListsItself.into()),
                ));
            }
            out.0.push(entry);
        }
        Ok(out)
    }
}
