//! The `JSONSchema` Resource: a description of data that a ResourceList entry points to (M2-105
//! §5).
//!
//! A *JSON Schema* is a JSON object that says what shape other JSON takes.
//!
//! # Examples
//!
//! ```
//! use tutti_midi_ci_pe::header::Json;
//! use tutti_midi_ci_pe::resource::json_schema::Schema;
//!
//! let json = Json::try_from(br#"{"title":"Drawbars","type":"array"}"#.as_slice()).unwrap();
//! let schema = Schema::new(json).unwrap();
//! assert!(schema.as_object().get("title").is_some());
//! ```

use crate::header;
use crate::property;

/// A JSON Schema, which is always a JSON object (M2-105 §5).
#[derive(Clone, Debug, PartialEq)]
pub struct Schema(header::Object);

impl Schema {
    /// Returns `json` as a schema, or `None` if it is not an object.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::resource::json_schema::Schema;
    ///
    /// assert!(Schema::new(Json::Bool(true)).is_none());
    /// ```
    #[must_use]
    pub fn new(json: header::Json) -> Option<Self> {
        match json {
            header::Json::Object(object) => Some(Self(object)),
            _ => None,
        }
    }

    /// Returns the schema object.
    #[must_use]
    pub fn as_object(&self) -> &header::Object {
        &self.0
    }

    pub(crate) fn to_json(&self) -> header::Json {
        header::Json::Object(self.0.clone())
    }

    pub(crate) fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        Self::new(json.clone())
            .ok_or_else(|| property::Error::new("JSONSchema", property::ValueError::NotAnObject))
    }
}

#[cfg(test)]
mod tests;
