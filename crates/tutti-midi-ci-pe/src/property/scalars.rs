use super::*;
use alloc::borrow::ToOwned;
use alloc::vec::Vec;

pub(crate) fn text(json: &header::Json) -> Option<&str> {
    json.as_str()
}

pub(crate) fn boolean(json: &header::Json) -> Option<bool> {
    match json {
        header::Json::Bool(b) => Some(*b),
        _ => None,
    }
}

pub(crate) fn integer(json: &header::Json) -> Option<i64> {
    match json {
        header::Json::Integer(n) => Some(*n),
        _ => None,
    }
}

pub(crate) fn unsigned32(json: &header::Json) -> Option<u32> {
    u32::try_from(integer(json)?).ok()
}

/// A required, non-empty text property.
pub(crate) fn required_text(fields: &mut Fields<'_>, name: &'static str) -> Result<Text, Error> {
    let text = fields.required(name, ExpectedJson::String, |j| text(j).map(str::to_owned))?;
    Text::new(&text).ok_or_else(|| fields.fail(name, ValueError::Missing))
}

/// A property that is an array of `T` read by `read`, each element or none.
pub(crate) fn list<T>(
    fields: &mut Fields<'_>,
    name: &'static str,
    read: impl Fn(&header::Json) -> Result<T, ValueError>,
) -> Result<Vec<T>, Error> {
    let Some(items) = fields.optional(name, ExpectedJson::Array, |j| {
        j.as_array().map(<[header::Json]>::to_vec)
    })?
    else {
        return Ok(Vec::new());
    };
    items
        .iter()
        .map(|item| read(item).map_err(|fault| fields.fail(name, fault)))
        .collect()
}

/// The unsigned 32-bit integer of a JSON value.
pub(crate) fn u32_json(value: u32) -> header::Json {
    header::Json::Integer(i64::from(value))
}
