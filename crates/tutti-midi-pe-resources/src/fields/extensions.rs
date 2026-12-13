use super::*;

/// The manufacturer-specific properties of an object: names that start `x-`
/// (M2-103 §6.1.4), kept and written back.
///
/// On the object of a List Resource a value is a plain value, or an array of plain
/// values (null, a boolean, a number or a string), never an object or a nested array
/// (§8.6.1); `Default` is that form. DeviceInfo's has any JSON value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PeExtensions {
    items: Vec<(PropertyName, PeJson)>,
    nested: bool,
}

/// A property of a list object that cannot be an extension.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExtensionError {
    /// A name that does not start with `x-`, so is not manufacturer-specific.
    #[error("{:?} does not start with \"x-\"", .0.as_str())]
    NotVendorName(PropertyName),
    /// A value of a list object that is an object or holds one, or an array that
    /// holds an array (M2-103 §8.6.1).
    #[error("a list object holds plain values and arrays of them, not objects")]
    Nested,
}

impl ExtensionError {
    fn check(value: &PeJson) -> Result<(), Self> {
        let plain = |j: &PeJson| j.is_scalar() || matches!(j, PeJson::Null);
        let flat = plain(value)
            || value
                .as_array()
                .is_some_and(|items| items.iter().all(plain));
        if flat { Ok(()) } else { Err(Self::Nested) }
    }
}

impl PeExtensions {
    /// Adds a property, replacing the value of one with the same name.
    ///
    /// # Errors
    ///
    /// [`ExtensionError::NotVendorName`] unless the name starts `x-`, and
    /// [`ExtensionError::Nested`] for a value a list object does not hold.
    pub fn insert(&mut self, name: PropertyName, value: PeJson) -> Result<(), ExtensionError> {
        if !name.as_str().starts_with("x-") {
            return Err(ExtensionError::NotVendorName(name));
        }
        if !self.nested {
            ExtensionError::check(&value)?;
        }
        match self.items.iter_mut().find(|(n, _)| *n == name) {
            Some((_, old)) => *old = value,
            None => self.items.push((name, value)),
        }
        Ok(())
    }

    /// The value of the property `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&PeJson> {
        self.items
            .iter()
            .find(|(n, _)| n.as_str() == name)
            .map(|(_, v)| v)
    }

    /// The properties, in order.
    pub fn iter(
        &self,
    ) -> impl ExactSizeIterator<Item = (&PropertyName, &PeJson)> + DoubleEndedIterator {
        self.items.iter().map(|(name, value)| (name, value))
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn write(&self, object: &mut PeObject) {
        for (name, value) in &self.items {
            object.insert(name.as_str(), value.clone());
        }
    }
}

/// The properties of one object being read: each is taken once, and what is
/// left is the manufacturer-specific ones (or a name that is none).
pub(crate) struct Fields<'a> {
    what: &'static str,
    left: Vec<(&'a str, &'a PeJson)>,
}

impl<'a> Fields<'a> {
    pub(crate) fn new(json: &'a PeJson, what: &'static str) -> Result<Self, PeDataError> {
        match json {
            PeJson::Object(object) => Ok(Self {
                what,
                left: object
                    .iter()
                    .map(|(name, value)| (name.as_str(), value))
                    .collect(),
            }),
            _ => Err(PeDataError::new(what, PeDataValueError::NotAnObject)),
        }
    }

    pub(crate) fn fail(&self, name: &str, fault: PeDataValueError) -> PeDataError {
        PeDataError::new(Place::of(self.what).property(name), fault)
    }

    /// The fault of the property `name` whose value is invalid for `why`.
    pub(crate) fn invalid(&self, name: &str, why: impl Into<InvalidValueError>) -> PeDataError {
        self.fail(name, PeDataValueError::NotValid(why.into()))
    }

    fn take(&mut self, name: &str) -> Option<&'a PeJson> {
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
        read: impl FnOnce(&'a PeJson) -> Option<T>,
    ) -> Result<Option<T>, PeDataError> {
        match self.take(name) {
            None => Ok(None),
            Some(json) => read(json)
                .map(Some)
                .ok_or_else(|| self.fail(name, PeDataValueError::WrongType(expected))),
        }
    }

    /// The property `name`, which the object must have.
    pub(crate) fn required<T>(
        &mut self,
        name: &'static str,
        expected: ExpectedJson,
        read: impl FnOnce(&'a PeJson) -> Option<T>,
    ) -> Result<T, PeDataError> {
        self.optional(name, expected, read)?
            .ok_or_else(|| self.fail(name, PeDataValueError::Missing))
    }

    /// The remaining properties: those that start `x-` are the manufacturer's;
    /// another that is a valid property name is a later version's and is
    /// dropped.
    ///
    /// # Errors
    ///
    /// [`PeDataValueError::NotValid`] for a name that is no property name.
    pub(crate) fn finish(self) -> Result<PeExtensions, PeDataError> {
        self.finish_as(PeExtensions::default())
    }

    /// [`finish`](Self::finish) for an object that is no list object: its
    /// extensions hold any JSON value.
    pub(crate) fn finish_unrestricted(self) -> Result<PeExtensions, PeDataError> {
        self.finish_as(PeExtensions {
            items: Vec::new(),
            nested: true,
        })
    }

    fn finish_as(self, mut extensions: PeExtensions) -> Result<PeExtensions, PeDataError> {
        for (name, value) in self.left {
            let valid = PropertyName::try_from(name).map_err(|e| {
                PeDataError::new(
                    Place::of(self.what).property(name),
                    PeDataValueError::NotValid(e.into()),
                )
            })?;
            if valid.as_str().starts_with("x-") {
                let place = Place::of(self.what).property(name);
                extensions.insert(valid, value.clone()).map_err(|e| {
                    PeDataError::new(
                        place,
                        PeDataValueError::NotValid(InvalidValueError::Extension(e)),
                    )
                })?;
            }
        }
        Ok(extensions)
    }
}
