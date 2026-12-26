use super::*;
use crate::property;
use crate::resource;
use alloc::vec::Vec;

/// The data of `ResourceList`: one entry for each Resource of the device (M2-103 §14).
///
/// ResourceList itself has no entry.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::Defined;
/// use tutti_midi_ci_pe::resource::resource_list::{Entry, List};
///
/// let list = List::new().with(Entry::state_list()).with(Entry::device_state());
/// assert_eq!(list.as_slice().len(), 2);
/// assert!(list.entry(&Defined::LocalOn).is_none());
/// ```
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
    /// Creates an empty list.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::resource_list::List;
    ///
    /// assert!(List::new().as_slice().is_empty());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an entry, replacing the one for the same Resource.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::resource_list::{Entry, List};
    ///
    /// let list = List::new().with(Entry::state_list()).with(Entry::state_list());
    /// assert_eq!(list.as_slice().len(), 1);
    /// ```
    #[must_use]
    pub fn with(mut self, entry: Entry) -> Self {
        match self.0.iter_mut().find(|e| e.resource == entry.resource) {
            Some(old) => *old = entry,
            None => self.0.push(entry),
        }
        self
    }

    /// Returns the entries, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[Entry] {
        &self.0
    }

    /// Returns the entry for `resource`, if the list has one.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::{Entry, List};
    ///
    /// let list = List::new().with(Entry::state_list());
    /// assert!(list.entry(&Defined::StateList).is_some());
    /// assert!(list.entry(&Defined::State).is_none());
    /// ```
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
