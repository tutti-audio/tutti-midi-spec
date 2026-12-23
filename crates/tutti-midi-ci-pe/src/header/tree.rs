//! The Property Data of a JSON Resource as a value: [`Json`], and the reader
//! and writer of its text (M2-103 §6.1).

use super::pairs::Pairs;
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

/// The deepest nesting of arrays and objects the reader accepts, an array and an object counting
/// alike. Property Data arrives from a peer, so the depth the reader recurses to is bounded. The
/// figure is this crate's own: M2-103 and M2-105 give no limit.
pub const MAX_JSON_DEPTH: usize = 32;

/// A finite non-integer number, as JSON writes one: no NaN, no infinity (M2-103 §6.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decimal(f64);

impl Decimal {
    /// The number, or `None` for NaN and infinity, which JSON cannot write.
    #[must_use]
    pub fn new(raw: f64) -> Option<Self> {
        raw.is_finite().then_some(Self(raw))
    }

    /// The number.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}

/// A JSON object: its properties in the order written, each name once. Two
/// objects are equal when they have the same properties, in whatever order (M2-103 §6.1).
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
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a property, replacing the value of one with the same name.
    pub fn insert(&mut self, name: impl Into<String>, value: Json) {
        let name = name.into();
        match self.0.iter_mut().find(|(n, _)| *n == name) {
            Some((_, old)) => *old = value,
            None => self.0.push((name, value)),
        }
    }

    /// The value of the property `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// The value of the property `name`, to change in place.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Json> {
        self.0.iter_mut().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Takes the property `name` out.
    pub fn remove(&mut self, name: &str) -> Option<Json> {
        let at = self.0.iter().position(|(n, _)| n == name)?;
        Some(self.0.remove(at).1)
    }

    /// The properties, in order.
    pub fn iter(&self) -> Pairs<'_, String, Json> {
        Pairs::new(&self.0)
    }

    /// How many properties there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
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

/// A JSON value: the Property Data of a Resource or a part of it, and the value
/// of a Header Data property, which is a scalar: [`is_scalar`](Json::is_scalar)
/// (M2-103 §7.1.1).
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
    /// A string, unescaped.
    String(String),
    /// An array.
    Array(Vec<Json>),
    /// An object.
    Object(Object),
}

/// Text that is not the JSON of Property Data (M2-103 §6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error(
    "the Property Data is not JSON of the Property Exchange form: it stops being so at byte {offset}"
)]
pub struct JsonError {
    /// The offset of the byte where the text stopped being the grammar, or its length when it
    /// ends too soon. A nesting deeper than [`MAX_JSON_DEPTH`] stops it at the bracket that
    /// opens one container too many, a name written twice in an object at the second name, and
    /// a string with a lone surrogate or a number too large to hold at its first byte.
    pub offset: usize,
}

impl Json {
    /// Whether this is a number, a boolean or a string: what a header property
    /// and a change of a Partial Set may be (M2-103 §7.1.1, §10).
    #[must_use]
    pub fn is_scalar(&self) -> bool {
        matches!(
            self,
            Self::Bool(_) | Self::Integer(_) | Self::Decimal(_) | Self::String(_)
        )
    }

    /// The string, if this is one.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// The object, if this is one.
    #[must_use]
    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Self::Object(object) => Some(object),
            _ => None,
        }
    }

    /// The array, if this is one.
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
