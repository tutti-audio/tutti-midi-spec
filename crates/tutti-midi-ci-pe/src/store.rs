//! Where a Responder (the device that answers) keeps its Resources and their data: [`Store`].
//!
//! You declare each Resource (one named thing that can be read or set), then put its data.
//! A [`Responder`](crate::Responder) answers from the store.
//!
//! # Examples
//!
//! A store with one switch:
//!
//! ```
//! use tutti_midi_ci_pe::Store;
//! use tutti_midi_ci_pe::property::Data;
//! use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
//!
//! let mut store = Store::new();
//! store.declare(Entry::standard(Defined::LocalOn).build().unwrap());
//! store.put(None, Data::LocalOn(true)).unwrap();
//! assert_eq!(store.resource_list().as_slice().len(), 1);
//! ```

use crate::header::ResourceId;
use crate::inquiry;
use crate::property;
use crate::resource;
use crate::resource::resource_list;
use alloc::vec::Vec;

use crate::resource::links::LinkRole;

/// Why the store refused data (M2-103 §8).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The Resource was never declared.
    #[error("{0} has no entry declared")]
    NotDeclared(resource::Resource),
    /// A `resId` (the id of one entry) was given where none is taken, or left out where one is
    /// required.
    #[error("the entry of {resource} says requireResId is {required}")]
    ResIdDisagrees {
        /// The Resource.
        resource: resource::Resource,
        /// Whether the declared entry requires a `resId`.
        required: bool,
    },
    /// A button or choice in the data would set a Resource that was never declared (M2-103
    /// §13.1.1).
    #[error("an action Link names {0}, which has no entry declared")]
    ActionNotDeclared(resource::Resource),
    /// A `selectorAction` Link (a choice) takes its options from a Resource that is not a List
    /// Resource (M2-103 §13.1.2).
    #[error("the options Resource {0} of a selector is not a List Resource")]
    OptionsNotAList(resource::Resource),
}

#[derive(Clone, Debug)]
struct Stored {
    entry: resource_list::Entry,
    values: Vec<(Option<ResourceId>, property::Data)>,
}

/// The Resources of a device, each with its entry and its data.
///
/// The entry says what the Resource allows, such as whether it can be set.
/// The `ResourceList` Resource is not stored: it is made from the entries (M2-103 §14).
///
/// # Examples
///
/// Declare a Resource, put its data, and read it back:
///
/// ```
/// use tutti_midi_ci_pe::Store;
/// use tutti_midi_ci_pe::inquiry::Target;
/// use tutti_midi_ci_pe::property::Data;
/// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
///
/// let mut store = Store::new();
/// store.declare(Entry::standard(Defined::LocalOn).build().unwrap());
/// let target = Target::try_from(Defined::LocalOn).unwrap();
/// assert_eq!(store.get(&target), None); // declared, with no data yet
///
/// store.put(None, Data::LocalOn(true)).unwrap();
/// assert_eq!(store.get(&target), Some(&Data::LocalOn(true)));
/// ```
#[derive(Clone, Debug, Default)]
pub struct Store {
    resources: Vec<Stored>,
}

impl Store {
    /// Creates an empty store.
    ///
    /// See [`Store`] for an example.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a Resource, or replaces the entry of one already there and keeps its data.
    ///
    /// # Examples
    ///
    /// Declaring again changes what the Resource allows:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// let mut store = Store::new();
    /// store.declare(Entry::standard(Defined::LocalOn).build().unwrap());
    /// store.put(None, Data::LocalOn(true)).unwrap();
    ///
    /// let entry = Entry::standard(Defined::LocalOn).can_subscribe(true).build().unwrap();
    /// store.declare(entry.clone());
    /// assert_eq!(store.entry(&Defined::LocalOn), Some(&entry));
    /// assert_eq!(store.resource_list().as_slice().len(), 1);
    /// ```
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

    /// Sets the data of a Resource, replacing what was there.
    ///
    /// Give `res_id` for a Resource that has several entries, and `None` otherwise.
    /// Declare first any Resource that a button or choice in the data would set.
    ///
    /// # Errors
    ///
    /// - [`Error::NotDeclared`] if the Resource was not declared.
    /// - [`Error::ResIdDisagrees`] if `res_id` is given and not taken, or required and not given.
    /// - [`Error::ActionNotDeclared`] if an action Link in the data sets an undeclared Resource.
    /// - [`Error::OptionsNotAList`] if a selector Link takes options from a Resource that is not a
    ///   list.
    ///
    /// # Examples
    ///
    /// Data before its declaration is refused, and so is an id on a single switch:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::header::ResourceId;
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    /// use tutti_midi_ci_pe::store::Error;
    ///
    /// let mut store = Store::new();
    /// let refused = store.put(None, Data::LocalOn(true));
    /// assert!(matches!(refused, Err(Error::NotDeclared(_))));
    ///
    /// store.declare(Entry::standard(Defined::LocalOn).build().unwrap());
    /// let id = ResourceId::new("one").unwrap();
    /// let refused = store.put(Some(id), Data::LocalOn(true));
    /// assert!(matches!(refused, Err(Error::ResIdDisagrees { required: false, .. })));
    /// ```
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

    /// Returns a copy in which no Resource can be subscribed to.
    ///
    /// Use it for a device that cannot tell anyone of a change.
    /// Its `ResourceList` offers no Subscription, and a request to start one is refused.
    ///
    /// # Examples
    ///
    /// The copy changes and the original does not:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// let mut store = Store::new();
    /// store.declare(Entry::standard(Defined::LocalOn).can_subscribe(true).build().unwrap());
    ///
    /// let quiet = store.without_subscriptions();
    /// assert!(!quiet.entry(&Defined::LocalOn).unwrap().can_subscribe());
    /// assert!(store.entry(&Defined::LocalOn).unwrap().can_subscribe());
    /// ```
    #[must_use]
    pub fn without_subscriptions(&self) -> Self {
        let mut store = self.clone();
        for stored in &mut store.resources {
            stored.entry = stored.entry.clone().not_subscribable();
        }
        store
    }

    /// Returns the entry declared for `resource`, or `None`.
    ///
    /// # Examples
    ///
    /// Only declared Resources have one:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// let mut store = Store::new();
    /// store.declare(Entry::standard(Defined::LocalOn).build().unwrap());
    /// assert!(store.entry(&Defined::LocalOn).is_some());
    /// assert!(store.entry(&Defined::DeviceInfo).is_none());
    /// ```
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

    /// Returns the data of a Resource or of one of its entries, or `None` if it has none.
    ///
    /// See [`Store`] for an example.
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

    /// Returns the data of `ResourceList`: every declared entry, in the order declared.
    ///
    /// # Examples
    ///
    /// Two Resources, listed in order:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// let mut store = Store::new();
    /// store.declare(Entry::standard(Defined::DeviceInfo).build().unwrap());
    /// store.declare(Entry::standard(Defined::LocalOn).build().unwrap());
    ///
    /// let list = store.resource_list();
    /// let names: Vec<_> = list.into_iter().map(|e| e.resource().as_str().to_string()).collect();
    /// assert_eq!(names, ["DeviceInfo", "LocalOn"]);
    /// ```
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
