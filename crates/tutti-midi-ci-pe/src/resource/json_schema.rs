//! The Property Data of the JSONSchema Resource, a JSON Schema a ResourceList entry refers to
//! (M2-105 section 5).

use crate::header;
use crate::property;

/// The Property Data of JSONSchema: a JSON Schema, an object (M2-105 §5).
#[derive(Clone, Debug, PartialEq)]
pub struct Schema(header::Object);

impl Schema {
    /// The schema `json` is, or `None` unless it is an object.
    #[must_use]
    pub fn new(json: header::Json) -> Option<Self> {
        match json {
            header::Json::Object(object) => Some(Self(object)),
            _ => None,
        }
    }

    /// The schema.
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
