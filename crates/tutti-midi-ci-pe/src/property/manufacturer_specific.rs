use super::*;
use alloc::vec::Vec;

/// The extra properties a manufacturer adds to an object, whose names start with `x-` (M2-103
/// §6.1.4).
///
/// They are kept when data is read, and written out unchanged.
///
/// # Examples
///
/// Adding one and reading it back:
///
/// ```
/// use tutti_midi_ci_pe::header::{Json, PropertyName};
/// use tutti_midi_ci_pe::property::ManufacturerSpecific;
///
/// let mut extra = ManufacturerSpecific::default();
/// let name = PropertyName::new("x-colour").unwrap();
/// extra.insert(name, Json::from("red")).unwrap();
/// assert_eq!(extra.get("x-colour"), Some(&Json::from("red")));
/// ```
///
/// # Which values are allowed
///
/// An object in a List Resource takes a plain value or an array of plain values (§8.6.1).
/// Plain means null, a boolean, a number or a string. [`Default`] makes a set with this rule.
///
/// The set read from `DeviceInfo` takes any JSON value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ManufacturerSpecific {
    items: Vec<(PropertyName, header::Json)>,
    nested: bool,
}

/// Why a manufacturer's property was refused (M2-103 §6.1.4).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ManufacturerSpecificError {
    /// The name does not start with `x-`.
    #[error("{:?} does not start with \"x-\"", .0.as_str())]
    NotVendorName(PropertyName),
    /// The value is an object, or an array with an object or array inside (M2-103 §8.6.1).
    #[error("a list object holds plain values and arrays of them, not objects")]
    Nested,
}

impl ManufacturerSpecificError {
    fn check(value: &header::Json) -> Result<(), Self> {
        let plain = |j: &header::Json| j.is_scalar() || matches!(j, header::Json::Null);
        let flat = plain(value)
            || value
                .as_array()
                .is_some_and(|items| items.iter().all(plain));
        if flat { Ok(()) } else { Err(Self::Nested) }
    }
}

impl ManufacturerSpecific {
    /// Adds a property, or replaces the value of the one with the same name.
    ///
    /// # Errors
    ///
    /// - [`ManufacturerSpecificError::NotVendorName`] if the name does not start with `x-`.
    /// - [`ManufacturerSpecificError::Nested`] if a list object cannot carry the value.
    ///
    /// # Examples
    ///
    /// A name without `x-` and a nested object are both refused:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{Json, Object, PropertyName};
    /// use tutti_midi_ci_pe::property::{ManufacturerSpecific, ManufacturerSpecificError};
    ///
    /// let mut extra = ManufacturerSpecific::default();
    ///
    /// let plain = PropertyName::new("colour").unwrap();
    /// let refused = extra.insert(plain.clone(), Json::Null);
    /// assert_eq!(refused, Err(ManufacturerSpecificError::NotVendorName(plain)));
    ///
    /// let name = PropertyName::new("x-colour").unwrap();
    /// let refused = extra.insert(name, Json::Object(Object::new()));
    /// assert_eq!(refused, Err(ManufacturerSpecificError::Nested));
    /// assert!(extra.is_empty());
    /// ```
    pub fn insert(
        &mut self,
        name: PropertyName,
        value: header::Json,
    ) -> Result<(), ManufacturerSpecificError> {
        if !name.as_str().starts_with("x-") {
            return Err(ManufacturerSpecificError::NotVendorName(name));
        }
        if !self.nested {
            ManufacturerSpecificError::check(&value)?;
        }
        match self.items.iter_mut().find(|(n, _)| *n == name) {
            Some((_, old)) => *old = value,
            None => self.items.push((name, value)),
        }
        Ok(())
    }

    /// Returns the value of the property `name`, or `None` if there is none.
    ///
    /// See the [type's example](ManufacturerSpecific#examples).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&header::Json> {
        self.items
            .iter()
            .find(|(n, _)| n.as_str() == name)
            .map(|(_, v)| v)
    }

    /// Returns the names and values, in the order they were added.
    ///
    /// # Examples
    ///
    /// Replacing a value keeps its position:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{Json, PropertyName};
    /// use tutti_midi_ci_pe::property::ManufacturerSpecific;
    ///
    /// let mut extra = ManufacturerSpecific::default();
    /// for (name, value) in [("x-a", 1), ("x-b", 2), ("x-a", 3)] {
    ///     let name = PropertyName::new(name).unwrap();
    ///     extra.insert(name, Json::Integer(value)).unwrap();
    /// }
    ///
    /// let values: Vec<_> = extra.iter().map(|(_, value)| value.clone()).collect();
    /// assert_eq!(values, [Json::Integer(3), Json::Integer(2)]);
    /// ```
    pub fn iter(
        &self,
    ) -> impl ExactSizeIterator<Item = (&PropertyName, &header::Json)> + DoubleEndedIterator {
        self.items.iter().map(|(name, value)| (name, value))
    }

    /// Returns `true` if there are no properties.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn write(&self, object: &mut header::Object) {
        for (name, value) in &self.items {
            object.insert(name.as_str(), value.clone());
        }
    }
}

/// The properties of one object being read: each is taken once, and what is
/// left is the manufacturer-specific ones (or a name that is none).
pub(crate) struct Fields<'a> {
    what: &'static str,
    left: Vec<(&'a str, &'a header::Json)>,
}

impl<'a> Fields<'a> {
    pub(crate) fn new(json: &'a header::Json, what: &'static str) -> Result<Self, Error> {
        match json {
            header::Json::Object(object) => Ok(Self {
                what,
                left: object
                    .iter()
                    .map(|(name, value)| (name.as_str(), value))
                    .collect(),
            }),
            _ => Err(Error::new(what, ValueError::NotAnObject)),
        }
    }

    pub(crate) fn fail(&self, name: &str, fault: ValueError) -> Error {
        Error::new(Path::new(self.what).property(name), fault)
    }

    /// The fault of the property `name` whose value is invalid for `why`.
    pub(crate) fn invalid(&self, name: &str, why: impl Into<InvalidValueError>) -> Error {
        self.fail(name, ValueError::NotValid(why.into()))
    }

    fn take(&mut self, name: &str) -> Option<&'a header::Json> {
        let at = self.left.iter().position(|(n, _)| *n == name)?;
        Some(self.left.remove(at).1)
    }

    /// The property `name` read by `read`, or `None` when it is absent.
    ///
    /// # Errors
    ///
    /// The property is there and `read` refuses it, as `expected`.
    pub(crate) fn optional<T>(
        &mut self,
        name: &'static str,
        expected: ExpectedJson,
        read: impl FnOnce(&'a header::Json) -> Option<T>,
    ) -> Result<Option<T>, Error> {
        match self.take(name) {
            None => Ok(None),
            Some(json) => read(json)
                .map(Some)
                .ok_or_else(|| self.fail(name, ValueError::WrongType(expected))),
        }
    }

    /// The property `name`, which the object must have.
    pub(crate) fn required<T>(
        &mut self,
        name: &'static str,
        expected: ExpectedJson,
        read: impl FnOnce(&'a header::Json) -> Option<T>,
    ) -> Result<T, Error> {
        self.optional(name, expected, read)?
            .ok_or_else(|| self.fail(name, ValueError::Missing))
    }

    /// The remaining properties: those that start `x-` are the manufacturer's;
    /// another that is a valid property name is a later version's and is
    /// dropped.
    ///
    /// # Errors
    ///
    /// [`ValueError::NotValid`] for a name that is no property name.
    pub(crate) fn finish(self) -> Result<ManufacturerSpecific, Error> {
        self.finish_as(ManufacturerSpecific::default())
    }

    /// [`finish`](Self::finish) for an object that is not in a list: its extra properties take any
    /// JSON value.
    pub(crate) fn finish_unrestricted(self) -> Result<ManufacturerSpecific, Error> {
        self.finish_as(ManufacturerSpecific {
            items: Vec::new(),
            nested: true,
        })
    }

    fn finish_as(
        self,
        mut manufacturer_specific: ManufacturerSpecific,
    ) -> Result<ManufacturerSpecific, Error> {
        for (name, value) in self.left {
            let valid = PropertyName::try_from(name).map_err(|e| {
                Error::new(
                    Path::new(self.what).property(name),
                    ValueError::NotValid(e.into()),
                )
            })?;
            if valid.as_str().starts_with("x-") {
                let place = Path::new(self.what).property(name);
                manufacturer_specific
                    .insert(valid, value.clone())
                    .map_err(|e| {
                        Error::new(place, ValueError::NotValid(InvalidValueError::Extension(e)))
                    })?;
            }
        }
        Ok(manufacturer_specific)
    }
}
