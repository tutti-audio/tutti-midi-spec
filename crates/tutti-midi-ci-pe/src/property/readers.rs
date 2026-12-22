use super::*;
use tutti_midi1::U7;

/// An array of integers as JSON.
pub(crate) fn ints(values: &[u8]) -> header::Json {
    header::Json::Array(
        values
            .iter()
            .map(|&n| header::Json::Integer(i64::from(n)))
            .collect(),
    )
}

/// The integer `n` as the `T` of raw width `R`.
pub(crate) fn narrowed<R, T>(n: i64) -> Result<T, InvalidValueError>
where
    R: TryFrom<i64, Error = TryFromIntError>,
    T: TryFrom<R>,
    InvalidValueError: From<T::Error>,
{
    let raw = R::try_from(n).map_err(|source| InvalidValueError::Width {
        value: n,
        bits: u32::try_from(8 * core::mem::size_of::<R>()).unwrap_or(u32::MAX),
        source,
    })?;
    Ok(T::try_from(raw)?)
}

/// An array of `N` 7-bit integers.
pub(crate) fn u7_array<const N: usize>(json: &header::Json) -> Option<[U7; N]> {
    let items = json.as_array()?;
    if items.len() != N {
        return None;
    }
    let mut out = [U7::new(0).unwrap(); N];
    for (slot, item) in out.iter_mut().zip(items) {
        let header::Json::Integer(n) = item else {
            return None;
        };
        *slot = U7::new(u8::try_from(*n).ok()?)?;
    }
    Some(out)
}
