use super::*;

/// The Property Data of ResourceList: an entry for each Resource of the device,
/// not counting ResourceList (M2-103 §14).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List(Vec<ResourceEntry>);

impl<'a> IntoIterator for &'a List {
    type Item = &'a ResourceEntry;
    type IntoIter = core::slice::Iter<'a, ResourceEntry>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl IntoIterator for List {
    type Item = ResourceEntry;
    type IntoIter = std::vec::IntoIter<ResourceEntry>;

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
    pub fn with(mut self, entry: ResourceEntry) -> Self {
        match self.0.iter_mut().find(|e| e.resource == entry.resource) {
            Some(old) => *old = entry,
            None => self.0.push(entry),
        }
        self
    }

    /// The entries, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[ResourceEntry] {
        &self.0
    }

    /// The entry for `resource`.
    #[must_use]
    pub fn entry<R>(&self, resource: &R) -> Option<&ResourceEntry>
    where
        kind::Resource: PartialEq<R>,
    {
        self.0.iter().find(|e| e.resource == *resource)
    }

    pub(crate) fn to_json(&self) -> header::Json {
        header::Json::Array(self.0.iter().map(ResourceEntry::to_json).collect())
    }

    pub(crate) fn from_items(items: &[header::Json]) -> Result<Self, fields::DataError> {
        let mut out = Self::new();
        for item in items {
            let entry = ResourceEntry::from_json(item)?;
            if out.entry(&entry.resource).is_some() {
                return Err(fields::DataError::new(
                    entry.resource.as_str(),
                    fields::ValueError::Conflicts(Conflict::DuplicateEntry),
                ));
            }
            if entry.resource == StandardResource::ResourceList {
                return Err(fields::DataError::new(
                    "ResourceList",
                    fields::ValueError::NotValid(EntryError::ListsItself.into()),
                ));
            }
            out.0.push(entry);
        }
        Ok(out)
    }
}
