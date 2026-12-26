//! Changes to part of a Resource's data: a Partial Set or a `partial` Subscription update
//! (M2-103 §10, §11.1), as JSON Pointers (RFC 6901) with new values.

use alloc::string::String;
use alloc::vec::Vec;
use core::convert::Infallible;

use tutti_midi_derive::CheckedText;

use super::pairs::Pairs;
use super::tree::{Decimal, Json, Object};

/// The path to one place in JSON data, such as `/pads/0/note` (a JSON Pointer, RFC 6901).
///
/// It is empty, or one or more `/name` parts. In a name, `~0` stands for `~` and `~1` for `/`.
///
/// # Examples
///
/// A path, and a text that is not one:
///
/// ```
/// use tutti_midi_ci_pe::header::{JsonPointer, JsonPointerError};
///
/// assert!(JsonPointer::new("/pads/0/note").is_some());
/// assert_eq!(JsonPointer::try_from("pads"), Err(JsonPointerError::NotRooted));
/// assert_eq!(JsonPointer::try_from("/a~2"), Err(JsonPointerError::BadEscape));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[checked_text(error = JsonPointerError, check = |t| JsonPointer::check(t))]
pub struct JsonPointer(String);

/// Why a text is not a [`JsonPointer`] (M2-103 §10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum JsonPointerError {
    /// A path that is not empty must start with `/`.
    #[error("a JSON Pointer is empty or starts with `/`")]
    NotRooted,
    /// A `~` must be followed by `0` or `1`.
    #[error("a `~` in a JSON Pointer is followed by `0` or `1`")]
    BadEscape,
}

impl From<Infallible> for JsonPointerError {
    fn from(never: Infallible) -> Self {
        match never {}
    }
}

impl JsonPointer {
    fn check(text: &str) -> Result<(), JsonPointerError> {
        if !text.is_empty() && !text.starts_with('/') {
            return Err(JsonPointerError::NotRooted);
        }
        let escaped = text
            .char_indices()
            .all(|(at, c)| c != '~' || matches!(text.as_bytes().get(at + 1), Some(b'0' | b'1')));
        if escaped {
            Ok(())
        } else {
            Err(JsonPointerError::BadEscape)
        }
    }

    /// Returns the names along the path, with `~0` and `~1` decoded.
    ///
    /// # Examples
    ///
    /// `~1` is a `/` inside a name:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::JsonPointer;
    ///
    /// let pointer = JsonPointer::new("/in~1out/0").unwrap();
    /// assert_eq!(pointer.tokens().collect::<Vec<_>>(), ["in/out", "0"]);
    /// ```
    pub fn tokens(&self) -> impl Iterator<Item = String> + '_ {
        self.0
            .split('/')
            .skip(1)
            .map(|token| token.replace("~1", "/").replace("~0", "~"))
    }
}

/// Why a change cannot be read or made (M2-103 §10).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum PartialError {
    /// The path leads nowhere in the data.
    ///
    /// A step on the way is missing or is a plain value, or an array index is past the end.
    #[error("{0} names no place in the Property Data")]
    NoSuchPlace(JsonPointer),
    /// The data of a partial change is not an object of paths and plain values.
    #[error("the Property Data of a partial change is not an object of pointers and scalars")]
    NotAChange,
}

/// Changes to parts of a Resource's data, for a Partial Set or a `partial` update (M2-103 §10).
///
/// Each change is a path and a new string, number or boolean. A path appears once.
///
/// # Examples
///
/// Changing one number inside a list:
///
/// ```
/// use tutti_midi_ci_pe::header::{Json, JsonPointer, PartialUpdate, PartialValue};
///
/// let data = Json::try_from(&br#"{"pads":[{"note":36}]}"#[..]).unwrap();
/// let change = PartialUpdate::new().with(
///     JsonPointer::new("/pads/0/note").unwrap(),
///     PartialValue::Integer(38),
/// );
/// let after = change.apply(&data).unwrap();
/// assert_eq!(after.encode(), br#"{"pads":[{"note":38}]}"#);
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartialUpdate(Vec<(JsonPointer, PartialValue)>);

/// The new value of one change (M2-103 §7.1.1, §10).
#[derive(Clone, Debug, PartialEq)]
pub enum PartialValue {
    /// `true` or `false`.
    Bool(bool),
    /// A number written without a point or an exponent.
    Integer(i64),
    /// A number written with a point or an exponent.
    Decimal(Decimal),
    /// A string, without its escapes.
    String(String),
}

impl From<PartialValue> for Json {
    fn from(value: PartialValue) -> Self {
        match value {
            PartialValue::Bool(b) => Self::Bool(b),
            PartialValue::Integer(n) => Self::Integer(n),
            PartialValue::Decimal(d) => Self::Decimal(d),
            PartialValue::String(s) => Self::String(s),
        }
    }
}

impl TryFrom<&Json> for PartialValue {
    type Error = PartialError;

    /// Reads the value of a change.
    ///
    /// # Errors
    ///
    /// Returns [`PartialError::NotAChange`] if the JSON is not a string, a number or a boolean.
    fn try_from(json: &Json) -> Result<Self, PartialError> {
        match json {
            Json::Bool(b) => Ok(Self::Bool(*b)),
            Json::Integer(n) => Ok(Self::Integer(*n)),
            Json::Decimal(d) => Ok(Self::Decimal(*d)),
            Json::String(s) => Ok(Self::String(s.clone())),
            Json::Null | Json::Array(_) | Json::Object(_) => Err(PartialError::NotAChange),
        }
    }
}

impl TryFrom<&Json> for PartialUpdate {
    type Error = PartialError;

    /// Reads the changes carried by a message's data.
    ///
    /// # Errors
    ///
    /// Returns [`PartialError::NotAChange`] if the data is not an object of paths, each with a
    /// string, number or boolean.
    fn try_from(json: &Json) -> Result<Self, PartialError> {
        let Json::Object(object) = json else {
            return Err(PartialError::NotAChange);
        };
        let mut update = Self::new();
        for (name, value) in object.iter() {
            let pointer = JsonPointer::new(name).ok_or(PartialError::NotAChange)?;
            update = update.with(pointer, PartialValue::try_from(value)?);
        }
        Ok(update)
    }
}

impl PartialUpdate {
    /// Creates an update with no changes.
    ///
    /// # Examples
    ///
    /// A new update is empty:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::PartialUpdate;
    ///
    /// assert!(PartialUpdate::new().is_empty());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a change, replacing any earlier one for the same path.
    ///
    /// # Examples
    ///
    /// The later value wins:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{JsonPointer, PartialUpdate, PartialValue};
    ///
    /// let level = JsonPointer::new("/level").unwrap();
    /// let change = PartialUpdate::new()
    ///     .with(level.clone(), PartialValue::Integer(1))
    ///     .with(level, PartialValue::Integer(2));
    /// assert_eq!(change.iter().len(), 1);
    /// ```
    #[must_use]
    pub fn with(mut self, pointer: JsonPointer, value: PartialValue) -> Self {
        match self.0.iter_mut().find(|(p, _)| *p == pointer) {
            Some((_, old)) => *old = value,
            None => self.0.push((pointer, value)),
        }
        self
    }

    /// Returns the changes, in the order added.
    ///
    /// # Examples
    ///
    /// Listing the paths:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{JsonPointer, PartialUpdate, PartialValue};
    ///
    /// let change = PartialUpdate::new()
    ///     .with(JsonPointer::new("/a").unwrap(), PartialValue::Bool(true));
    /// let paths: Vec<&str> = change.iter().map(|(path, _)| path.as_str()).collect();
    /// assert_eq!(paths, ["/a"]);
    /// ```
    pub fn iter(&self) -> Pairs<'_, JsonPointer, PartialValue> {
        Pairs::new(&self.0)
    }

    /// Returns whether there are no changes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Returns the data that carries the changes: an object whose names are the paths.
    ///
    /// # Examples
    ///
    /// The data of a Partial Set:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{JsonPointer, PartialUpdate, PartialValue};
    ///
    /// let change = PartialUpdate::new()
    ///     .with(JsonPointer::new("/level").unwrap(), PartialValue::Integer(90));
    /// assert_eq!(change.to_json().encode(), br#"{"/level":90}"#);
    /// ```
    #[must_use]
    pub fn to_json(&self) -> Json {
        Json::Object(self.object())
    }

    fn object(&self) -> Object {
        let mut object = Object::new();
        for (pointer, value) in &self.0 {
            object.insert(pointer.as_str(), value.clone().into());
        }
        object
    }

    /// Returns a copy of `data` with the changes made.
    ///
    /// An object's property is replaced, and added if the object has none of that name. An array
    /// element must already exist. The empty path replaces everything.
    ///
    /// # Errors
    ///
    /// Returns [`PartialError::NoSuchPlace`] for the first path that leads nowhere. `data` is not
    /// changed either way.
    ///
    /// # Examples
    ///
    /// A new property is added, and an index past the end is refused:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{Json, JsonPointer, PartialError, PartialUpdate, PartialValue};
    ///
    /// let data = Json::try_from(&br#"{"list":[1]}"#[..]).unwrap();
    /// let set = |path, value| {
    ///     let path = JsonPointer::new(path).unwrap();
    ///     PartialUpdate::new().with(path, PartialValue::Integer(value))
    /// };
    ///
    /// let added = set("/new", 5).apply(&data).unwrap();
    /// assert_eq!(added.encode(), br#"{"list":[1],"new":5}"#);
    ///
    /// let past_end = set("/list/1", 5).apply(&data);
    /// assert!(matches!(past_end, Err(PartialError::NoSuchPlace(_))));
    /// ```
    pub fn apply(&self, data: &Json) -> Result<Json, PartialError> {
        let mut out = data.clone();
        for (pointer, value) in &self.0 {
            let tokens: Vec<String> = pointer.tokens().collect();
            let place = place(&mut out, &tokens)
                .ok_or_else(|| PartialError::NoSuchPlace(pointer.clone()))?;
            *place = value.clone().into();
        }
        Ok(out)
    }
}

/// The value at `tokens` below `node`. The last token of an object that has no
/// such property adds it, as a null to be replaced.
fn place<'a>(node: &'a mut Json, tokens: &[String]) -> Option<&'a mut Json> {
    let Some((first, rest)) = tokens.split_first() else {
        return Some(node);
    };
    match node {
        Json::Object(object) => {
            if object.get(first).is_none() {
                if !rest.is_empty() {
                    return None;
                }
                object.insert(first.as_str(), Json::Null);
            }
            place(object.get_mut(first)?, rest)
        }
        Json::Array(items) => {
            let index = array_index(first)?;
            place(items.get_mut(index)?, rest)
        }
        _ => None,
    }
}

/// An array index token: digits with no leading zero (RFC 6901 §4).
fn array_index(token: &str) -> Option<usize> {
    let canonical = token == "0" || (!token.starts_with('0') && !token.is_empty());
    if canonical && token.bytes().all(|b| b.is_ascii_digit()) {
        token.parse().ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
