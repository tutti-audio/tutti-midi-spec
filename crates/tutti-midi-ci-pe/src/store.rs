//! [`Store`]: the Resources a Responder serves, and their data.

use crate::header::ResourceId;
use crate::inquiry;
use crate::property;
use crate::resource;
use crate::resource::resource_list;
use alloc::vec::Vec;

use crate::resource::links::LinkRole;

/// The error returned when the store cannot accept the data or entry (M2-103 §8).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum Error {
    /// No entry was declared for the Resource.
    #[error("{0} has no entry declared")]
    NotDeclared(resource::Resource),
    /// The entry says whether the Resource has a `resId`, and the value differs.
    #[error("the entry of {resource} says requireResId is {required}")]
    ResIdDisagrees {
        /// The Resource.
        resource: resource::Resource,
        /// What the entry says.
        required: bool,
    },
    /// An action Link of the data names a Resource with no entry declared (M2-103
    /// §13.1.1: an action Resource is listed in the ResourceList).
    #[error("an action Link names {0}, which has no entry declared")]
    ActionNotDeclared(resource::Resource),
    /// A `selectorAction` Link of the data has options that are no List Resource
    /// (M2-103 §13.1.2).
    #[error("the options Resource {0} of a selector is not a List Resource")]
    OptionsNotAList(resource::Resource),
}

#[derive(Clone, Debug)]
struct Stored {
    entry: resource_list::Entry,
    values: Vec<(Option<ResourceId>, property::Data)>,
}

/// The Resources of a device, each with its ResourceList entry and its data.
///
/// ResourceList itself is not stored: [`resource_list`](Self::resource_list)
/// is made from the entries (M2-103 §14).
#[derive(Clone, Debug, Default)]
pub struct Store {
    resources: Vec<Stored>,
}

impl Store {
    /// Creates an empty store.
    ///
    /// # Examples
    ///
    /// Declare a Resource, put its data, and read it back:
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::inquiry;
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list;
    ///
    /// let mut store = Store::new();
    /// store.declare(resource_list::Entry::standard(Defined::LocalOn).build().unwrap());
    /// store.put(None, Data::LocalOn(true)).unwrap();
    ///
    /// let target = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// assert_eq!(store.get(&target), Some(&Data::LocalOn(true)));
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares a Resource, replacing the entry of one declared before and
    /// keeping its data.
    pub fn declare(&mut self, entry: resource_list::Entry) {
        match self
            .resources
            .iter_mut()
            .find(|s| s.entry.resource() == entry.resource())
        {
            Some(stored) => stored.entry = entry,
            None => self.resources.push(Stored {
                entry,
                values: Vec::new(),
            }),
        }
    }

    /// Stores the Property Data of a Resource, replacing what was there. Use `res_id` for a Resource
    /// that has several entries.
    ///
    /// # Errors
    ///
    /// [`Error::NotDeclared`] for a Resource with no entry, and
    /// [`Error::ResIdDisagrees`] when `res_id` is given and the entry says
    /// there is none, or the reverse, and [`Error::ActionNotDeclared`] when
    /// a Link of the data is an action on a Resource with no entry, so the
    /// Resource of an action Link is declared before data linking to it is put;
    /// [`Error::OptionsNotAList`] for a selector Link whose options Resource
    /// is no List Resource.
    pub fn put(&mut self, res_id: Option<ResourceId>, data: property::Data) -> Result<(), Error> {
        let resource = data.resource();
        let entry = self
            .entry(&resource)
            .ok_or_else(|| Error::NotDeclared(resource.clone()))?;
        if entry.require_res_id() != res_id.is_some() {
            return Err(Error::ResIdDisagrees {
                resource,
                required: entry.require_res_id(),
            });
        }
        for link in data.links() {
            let acted = match &link.role {
                Some(LinkRole::SimpleAction(_)) => &link.resource,
                Some(LinkRole::SelectorAction(action)) => {
                    if !link.resource.is_list() {
                        return Err(Error::OptionsNotAList(link.resource.clone()));
                    }
                    &action.action_resource
                }
                _ => continue,
            };
            if self.entry(acted).is_none() {
                return Err(Error::ActionNotDeclared(acted.clone()));
            }
        }
        let stored = self
            .resources
            .iter_mut()
            .find(|s| *s.entry.resource() == resource)
            .ok_or_else(|| Error::NotDeclared(resource.clone()))?;
        match stored.values.iter_mut().find(|(id, _)| *id == res_id) {
            Some((_, old)) => *old = data,
            None => stored.values.push((res_id, data)),
        }
        Ok(())
    }

    /// The store with every entry declared not subscribable, for a device that
    /// has no way to tell its subscribers of a change: its ResourceList
    /// advertises no Subscription and a Subscription Start is refused.
    #[must_use]
    pub fn without_subscriptions(&self) -> Self {
        let mut store = self.clone();
        for stored in &mut store.resources {
            stored.entry = stored.entry.clone().not_subscribable();
        }
        store
    }

    /// The entry of the ResourceList for `resource`.
    #[must_use]
    pub fn entry<R>(&self, resource: &R) -> Option<&resource_list::Entry>
    where
        resource::Resource: PartialEq<R>,
    {
        self.resources
            .iter()
            .map(|s| &s.entry)
            .find(|e| e.resource() == resource)
    }

    /// Returns the Property Data of a Resource or of one of its entries, or `None` if it has none.
    #[must_use]
    pub fn get(&self, target: &inquiry::Target) -> Option<&property::Data> {
        self.resources
            .iter()
            .find(|s| s.entry.resource() == target.resource())?
            .values
            .iter()
            .find(|(id, _)| id.as_ref() == target.res_id())
            .map(|(_, data)| data)
    }

    /// The Property Data of ResourceList: the entries, in the order declared.
    #[must_use]
    pub fn resource_list(&self) -> resource_list::List {
        self.resources
            .iter()
            .fold(resource_list::List::new(), |list, s| {
                list.with(s.entry.clone())
            })
    }
}

#[cfg(test)]
mod tests;
