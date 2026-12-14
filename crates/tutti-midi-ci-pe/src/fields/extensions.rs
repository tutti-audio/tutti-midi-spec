use super::*;

/// The manufacturer's own properties of an object. The spec names them with a leading `x-`
/// (M2-103 section 6.1.4); they are kept when the data is read and written out unchanged.
///
/// On the object of a List Resource a value is a plain value, or an array of plain
/// values (null, a boolean, a number or a string), never an object or a nested array
/// (§8.6.1); `Default` is that form. DeviceInfo's has any JSON value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ManufacturerSpecific {
    items: Vec<(PropertyName, header::Json)>,
    nested: bool,
}

/// A property of a list object that cannot be an extension.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ManufacturerSpecificError {
    /// A name that does not start with `x-`, so is not manufacturer-specific.
    #[error("{:?} does not start with \"x-\"", .0.as_str())]
    NotVendorName(PropertyName),
    /// A value of a list object that is an object or holds one, or an array that
    /// holds an array (M2-103 §8.6.1).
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
    /// Adds a property, replacing the value of one with the same name.
    ///
    /// # Errors
    ///
    /// [`ManufacturerSpecificError::NotVendorName`] unless the name starts `x-`, and
    /// [`ManufacturerSpecificError::Nested`] for a value a list object does not hold.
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

    /// The value of the property `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&header::Json> {
        self.items
            .iter()
            .find(|(n, _)| n.as_str() == name)
            .map(|(_, v)| v)
    }

    /// The properties, in order.
    pub fn iter(
        &self,
    ) -> impl ExactSizeIterator<Item = (&PropertyName, &header::Json)> + DoubleEndedIterator {
        self.items.iter().map(|(name, value)| (name, value))
    }

    /// Whether there are none.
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
    pub(crate) fn new(json: &'a header::Json, what: &'static str) -> Result<Self, DataError> {
        match json {
            header::Json::Object(object) => Ok(Self {
                what,
                left: object
                    .iter()
                    .map(|(name, value)| (name.as_str(), value))
                    .collect(),
            }),
            _ => Err(DataError::new(what, ValueError::NotAnObject)),
        }
    }

    pub(crate) fn fail(&self, name: &str, fault: ValueError) -> DataError {
        DataError::new(Path::new(self.what).property(name), fault)
    }

    /// The fault of the property `name` whose value is invalid for `why`.
    pub(crate) fn invalid(&self, name: &str, why: impl Into<InvalidValueError>) -> DataError {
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
    ) -> Result<Option<T>, DataError> {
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
    ) -> Result<T, DataError> {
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
    pub(crate) fn finish(self) -> Result<ManufacturerSpecific, DataError> {
        self.finish_as(ManufacturerSpecific::default())
    }

    /// [`finish`](Self::finish) for an object that is no list object: its
    /// manufacturer_specific hold any JSON value.
    pub(crate) fn finish_unrestricted(self) -> Result<ManufacturerSpecific, DataError> {
        self.finish_as(ManufacturerSpecific {
            items: Vec::new(),
            nested: true,
        })
    }

    fn finish_as(
        self,
        mut manufacturer_specific: ManufacturerSpecific,
    ) -> Result<ManufacturerSpecific, DataError> {
        for (name, value) in self.left {
            let valid = PropertyName::try_from(name).map_err(|e| {
                DataError::new(
                    Path::new(self.what).property(name),
                    ValueError::NotValid(e.into()),
                )
            })?;
            if valid.as_str().starts_with("x-") {
                let place = Path::new(self.what).property(name);
                manufacturer_specific
                    .insert(valid, value.clone())
                    .map_err(|e| {
                        DataError::new(place, ValueError::NotValid(InvalidValueError::Extension(e)))
                    })?;
            }
        }
        Ok(manufacturer_specific)
    }
}
