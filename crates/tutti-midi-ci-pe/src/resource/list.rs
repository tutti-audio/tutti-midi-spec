//! The list type that the data of each List Resource is.
//!
//! # Examples
//!
//! A list of entries, taken back as a `Vec`:
//!
//! ```
//! use tutti_midi_ci_pe::property::Text;
//! use tutti_midi_ci_pe::resource::list::EntryList;
//! use tutti_midi_ci_pe::resource::mode_list::{Entry, ModeId};
//!
//! let mode = Entry::new(ModeId::new("multi").unwrap(), Text::new("Multi").unwrap());
//! let list = EntryList::from(vec![mode.clone()]);
//! assert_eq!(list.into_vec(), vec![mode]);
//! ```

use crate::property;
use alloc::vec::Vec;

use crate::header;
use crate::resource::Defined;
use crate::resource::links;
use crate::resource::{channels, controllers::CtrlMapEntry, mode_list, program_list, state};

/// The entries of a List Resource, in order.
///
/// It is the data of ChannelList (M2-105 §4.3), AllCtrlList and ChCtrlList (M2-117 §2, §3),
/// CtrlMapList (M2-117 §4), ProgramList (M2-107 §2.2), ModeList (M2-106 §2.2) and StateList
/// (M2-111 §2.3).
///
/// Most entry types make a list with `From`. The two controller lists use `TryFrom`, which refuses
/// a controller listed twice.
#[derive(Clone, Debug, PartialEq)]
pub struct EntryList<T>(Vec<T>);

impl<T> Default for EntryList<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> EntryList<T> {
    pub(crate) fn new(entries: Vec<T>) -> Self {
        Self(entries)
    }

    /// Returns the entries, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[T] {
        &self.0
    }

    /// Returns the entries as a `Vec`, consuming the list.
    ///
    /// See the [module example](crate::resource::list#examples).
    #[must_use]
    pub fn into_vec(self) -> Vec<T> {
        self.0
    }
}

impl<'a, T> IntoIterator for &'a EntryList<T> {
    type Item = &'a T;
    type IntoIter = core::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<T> IntoIterator for EntryList<T> {
    type Item = T;
    type IntoIter = alloc::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

/// An entry of a list Resource, read from and written to one JSON element.
pub(crate) trait ListEntry: Sized {
    /// The List Resource the entry is of.
    const RESOURCE: Defined;

    /// The list as the Property Data of its Resource.
    fn wrap(list: EntryList<Self>) -> property::Data;

    /// The Links of the entry.
    fn links(&self) -> &[links::Link] {
        &[]
    }

    /// The JSON element of the entry.
    fn to_json(&self) -> header::Json;

    /// The entry of the JSON element `json`.
    fn from_json(json: &header::Json) -> Result<Self, property::Error>;

    /// Whether `entries` are a list of the Resource; every list is.
    fn check_list(_entries: &[Self]) -> Result<(), property::Error> {
        Ok(())
    }
}

impl<T> EntryList<T> {
    pub(crate) fn from_items(items: &[header::Json]) -> Result<Self, property::Error>
    where
        T: ListEntry,
    {
        let entries = items
            .iter()
            .map(T::from_json)
            .collect::<Result<Vec<_>, _>>()?;
        T::check_list(&entries)?;
        Ok(Self::new(entries))
    }
}

/// An entry of a list whose entries have no rule across them: any entries are a list. A list
/// of controllers is `TryFrom`, which refuses a controller listed twice.
pub(crate) trait Unchecked: ListEntry {}

impl<T: Unchecked> From<Vec<T>> for EntryList<T> {
    fn from(entries: Vec<T>) -> Self {
        Self::new(entries)
    }
}

impl Unchecked for channels::Entry {}
impl Unchecked for mode_list::Entry {}
impl Unchecked for program_list::Entry {}
impl Unchecked for CtrlMapEntry {}
impl Unchecked for state::Entry {}

impl<T> AsRef<[T]> for EntryList<T> {
    fn as_ref(&self) -> &[T] {
        &self.0
    }
}
