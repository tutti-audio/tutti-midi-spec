use super::*;

pub(crate) fn text(json: &PeJson) -> Option<&str> {
    json.as_str()
}

pub(crate) fn boolean(json: &PeJson) -> Option<bool> {
    match json {
        PeJson::Bool(b) => Some(*b),
        _ => None,
    }
}

pub(crate) fn integer(json: &PeJson) -> Option<i64> {
    match json {
        PeJson::Integer(n) => Some(*n),
        _ => None,
    }
}

pub(crate) fn unsigned32(json: &PeJson) -> Option<u32> {
    u32::try_from(integer(json)?).ok()
}

/// A required, non-empty text property.
pub(crate) fn required_text(
    fields: &mut Fields<'_>,
    name: &'static str,
) -> Result<PeText, PeDataError> {
    let text = fields.required(name, ExpectedJson::String, |j| text(j).map(str::to_owned))?;
    PeText::new(&text).ok_or_else(|| fields.fail(name, PeDataValueError::Missing))
}

/// A property that is an array of `T` read by `read`, each element or none.
pub(crate) fn list<T>(
    fields: &mut Fields<'_>,
    name: &'static str,
    read: impl Fn(&PeJson) -> Result<T, PeDataValueError>,
) -> Result<Vec<T>, PeDataError> {
    let Some(items) = fields.optional(name, ExpectedJson::Array, |j| {
        j.as_array().map(<[PeJson]>::to_vec)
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
pub(crate) fn u32_json(value: u32) -> PeJson {
    PeJson::Integer(i64::from(value))
}
