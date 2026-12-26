//! The header properties that have no field of their own, and the collection that keeps them.

use super::limits::PropertyName;
use super::pairs::Pairs;
use super::tree::Json;
use alloc::string::String;
use alloc::vec::Vec;

/// The property names the header types carry themselves.
const RESERVED: &[&str] = &[
    "resource",
    "resId",
    "mutualEncoding",
    "flowControl",
    "offset",
    "limit",
    "setPartial",
    "mediaType",
    "status",
    "message",
    "cacheTime",
    "totalCount",
    "subscribeId",
    "command",
    "endedBy",
];

/// Why a property cannot be added as an extra one (M2-103 §7.5).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ExtraError {
    /// The header types already have a field for this name.
    #[error("{0:?} is a property of the header types, not an extra property")]
    Reserved(String),
    /// A header value must be a number, a boolean or a string (M2-103 §7.1.1).
    #[error("a header property is a scalar, not an object, an array or null")]
    NotScalar,
}

/// The header properties that have no field of their own.
///
/// These are manufacturer properties starting `x-` (M2-103 §6.1.4) and those of a later version
/// of the spec (§7.6). They keep the order read or added.
///
/// # Examples
///
/// Adding a manufacturer property, and the two refusals:
///
/// ```
/// use tutti_midi_ci_pe::header::{Extra, ExtraError, Json, PropertyName};
///
/// let mut extra = Extra::default();
/// let color = PropertyName::new("x-color").unwrap();
/// extra.insert(color.clone(), "red".into()).unwrap();
/// assert_eq!(extra.get("x-color"), Some(&Json::from("red")));
///
/// assert_eq!(extra.insert(color, Json::Null), Err(ExtraError::NotScalar));
/// let status = PropertyName::new("status").unwrap();
/// assert!(matches!(extra.insert(status, Json::Integer(1)), Err(ExtraError::Reserved(_))));
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra(Vec<(PropertyName, Json)>);

impl Extra {
    /// Adds a property, replacing any value of the same name.
    ///
    /// # Errors
    ///
    /// Returns [`ExtraError::Reserved`] if the header types have a field for the name. Returns
    /// [`ExtraError::NotScalar`] if the value is not a number, boolean or string.
    ///
    /// # Examples
    ///
    /// See the [type's example](Extra#examples).
    pub fn insert(&mut self, name: PropertyName, value: Json) -> Result<(), ExtraError> {
        if RESERVED.contains(&name.as_str()) {
            return Err(ExtraError::Reserved(name.into()));
        }
        if !value.is_scalar() {
            return Err(ExtraError::NotScalar);
        }
        match self.0.iter_mut().find(|(n, _)| *n == name) {
            Some((_, old)) => *old = value,
            None => self.0.push((name, value)),
        }
        Ok(())
    }

    /// Returns the value of the property `name`.
    ///
    /// See the [type's example](Extra#examples).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.0
            .iter()
            .find(|(n, _)| n.as_str() == name)
            .map(|(_, v)| v)
    }

    /// Returns the properties in order.
    ///
    /// # Examples
    ///
    /// Counting them:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{Extra, Json, PropertyName};
    ///
    /// let mut extra = Extra::default();
    /// extra.insert(PropertyName::new("x-a").unwrap(), Json::Bool(true)).unwrap();
    /// assert_eq!(extra.iter().len(), 1);
    /// ```
    pub fn iter(&self) -> Pairs<'_, PropertyName, Json> {
        Pairs::new(&self.0)
    }

    /// Returns whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
