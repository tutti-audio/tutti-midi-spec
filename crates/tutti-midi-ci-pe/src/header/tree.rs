//! The data of a JSON Resource as a value, [`Json`], and the objects and numbers inside it
//! (M2-103 §6.1).

use super::pairs::Pairs;
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

/// The most arrays and objects that may be nested in data that is read.
///
/// Data comes from another device, so the reader limits how deep it goes. The number is this
/// crate's own: M2-103 and M2-105 give no limit.
pub const MAX_JSON_DEPTH: usize = 32;

/// A number with a fraction or an exponent, never NaN or infinity (M2-103 §6.1).
///
/// # Examples
///
/// JSON cannot write infinity:
///
/// ```
/// use tutti_midi_ci_pe::header::Decimal;
///
/// assert_eq!(Decimal::new(0.5).map(Decimal::get), Some(0.5));
/// assert!(Decimal::new(f64::INFINITY).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decimal(f64);

impl Decimal {
    /// Creates a decimal, or returns `None` for NaN and infinity.
    ///
    /// See the [type's example](Decimal#examples).
    #[must_use]
    pub fn new(raw: f64) -> Option<Self> {
        raw.is_finite().then_some(Self(raw))
    }

    /// Returns the number.
    ///
    /// See [`Decimal`](Decimal#examples) for an example.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}

/// A JSON object: named values, each name once, kept in the order written.
///
/// Two objects are equal if they have the same properties in any order (M2-103 §6.1).
///
/// # Examples
///
/// Building an object, then changing and removing a property:
///
/// ```
/// use tutti_midi_ci_pe::header::{Json, Object};
///
/// let mut object = Object::new();
/// object.insert("name", "Lead".into());
/// object.insert("level", Json::Integer(90));
/// // Setting a name again replaces its value.
/// object.insert("level", Json::Integer(100));
/// assert_eq!(object.len(), 2);
/// assert_eq!(object.get("level"), Some(&Json::Integer(100)));
///
/// assert_eq!(object.remove("name"), Some(Json::from("Lead")));
/// assert_eq!(object.get("name"), None);
/// ```
#[derive(Clone, Debug, Default)]
pub struct Object(Vec<(String, Json)>);

impl PartialEq for Object {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .all(|(name, value)| other.get(name) == Some(value))
    }
}

impl Object {
    /// Creates an empty object.
    ///
    /// # Examples
    ///
    /// It has no properties:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Object;
    ///
    /// assert!(Object::new().is_empty());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a property, replacing any value of the same name.
    ///
    /// See the [type's example](Object#examples).
    pub fn insert(&mut self, name: impl Into<String>, value: Json) {
        let name = name.into();
        match self.0.iter_mut().find(|(n, _)| *n == name) {
            Some((_, old)) => *old = value,
            None => self.0.push((name, value)),
        }
    }

    /// Returns the value of the property `name`.
    ///
    /// See the [type's example](Object#examples).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Returns the value of the property `name` to change in place.
    ///
    /// # Examples
    ///
    /// Raising a number:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{Json, Object};
    ///
    /// let mut object = Object::new();
    /// object.insert("level", Json::Integer(1));
    /// if let Some(Json::Integer(level)) = object.get_mut("level") {
    ///     *level += 1;
    /// }
    /// assert_eq!(object.get("level"), Some(&Json::Integer(2)));
    /// ```
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Json> {
        self.0.iter_mut().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Removes the property `name` and returns its value.
    ///
    /// See the [type's example](Object#examples).
    pub fn remove(&mut self, name: &str) -> Option<Json> {
        let at = self.0.iter().position(|(n, _)| n == name)?;
        Some(self.0.remove(at).1)
    }

    /// Returns the properties in order.
    ///
    /// # Examples
    ///
    /// The order is the one written:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{Json, Object};
    ///
    /// let mut object = Object::new();
    /// object.insert("b", Json::Null);
    /// object.insert("a", Json::Null);
    /// let names: Vec<&String> = object.iter().map(|(name, _)| name).collect();
    /// assert_eq!(names, ["b", "a"]);
    /// ```
    pub fn iter(&self) -> Pairs<'_, String, Json> {
        Pairs::new(&self.0)
    }

    /// Returns the number of properties.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Returns whether there are no properties.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The object of `members`, whose names the reader has checked are each there once.
    pub(super) fn from_distinct(members: Vec<(String, Json)>) -> Self {
        Self(members)
    }
}

impl IntoIterator for Object {
    type Item = (String, Json);
    type IntoIter = alloc::vec::IntoIter<(String, Json)>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

/// A JSON value: the data of a Resource, or one header property.
///
/// A header property is a plain value, never an array, object or `null` (M2-103 §7.1.1).
///
/// # Examples
///
/// Reading text, looking inside, and writing it again:
///
/// ```
/// use tutti_midi_ci_pe::header::Json;
///
/// let text = br#"{"name":"Lead","notes":[60,64]}"#;
/// let data = Json::try_from(&text[..]).unwrap();
/// let object = data.as_object().unwrap();
/// assert_eq!(object.get("name").and_then(Json::as_str), Some("Lead"));
/// assert_eq!(object.get("notes").and_then(Json::as_array).map(<[_]>::len), Some(2));
/// assert_eq!(data.encode(), text);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number written without a point or an exponent.
    Integer(i64),
    /// A number written with a point or an exponent.
    Decimal(Decimal),
    /// A string, without its escapes.
    String(String),
    /// An array.
    Array(Vec<Json>),
    /// An object.
    Object(Object),
}

/// The text is not JSON of the kind Property Exchange uses (M2-103 §6.1).
///
/// # Examples
///
/// A name written twice stops the reading at the second name:
///
/// ```
/// use tutti_midi_ci_pe::header::Json;
///
/// let error = Json::try_from(&br#"{"a":1,"a":2}"#[..]).unwrap_err();
/// assert_eq!(error.offset, 7);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error(
    "the Property Data is not JSON of the Property Exchange form: it stops being so at byte {offset}"
)]
pub struct JsonError {
    /// Where the text stopped making sense: the byte's position, or the length if it ends too soon.
    ///
    /// Too deep a nesting stops at the bracket that goes one past [`MAX_JSON_DEPTH`]. A string with
    /// half a surrogate pair, or a number too big to store, stops at its first byte.
    pub offset: usize,
}

impl Json {
    /// Returns whether this is a number, a boolean or a string.
    ///
    /// Only these can be a header property or a partial change (M2-103 §7.1.1, §10).
    ///
    /// # Examples
    ///
    /// `null` and arrays are not plain values:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    ///
    /// assert!(Json::Integer(3).is_scalar());
    /// assert!(!Json::Null.is_scalar());
    /// assert!(!Json::Array(vec![]).is_scalar());
    /// ```
    #[must_use]
    pub fn is_scalar(&self) -> bool {
        matches!(
            self,
            Self::Bool(_) | Self::Integer(_) | Self::Decimal(_) | Self::String(_)
        )
    }

    /// Returns the string, if this is one.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// Returns the object, if this is one.
    #[must_use]
    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Self::Object(object) => Some(object),
            _ => None,
        }
    }

    /// Returns the items, if this is an array.
    #[must_use]
    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }
}

impl From<bool> for Json {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for Json {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<&str> for Json {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<String> for Json {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

#[cfg(test)]
mod tests;
