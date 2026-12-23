//! The field readers every Universal System Exclusive grammar is built from, over a message's
//! payload bytes. Each reads one field from the front of its input, leaves the input after it,
//! and says why it cannot: the message ends there ([`MalformedError::Truncated`]) or the field
//! holds a value its table does not define ([`MalformedError::Field`]). A value of several bytes
//! is least significant byte first (M1 p.40, p.57; p.36) unless its reader says otherwise.

use tutti_midi1::data_types::{U21, U28};
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};

use crate::universal::MalformedError;

/// The result of a field reader.
pub(crate) type ReadResult<T> = Result<T, MalformedError>;

/// The next byte.
pub(crate) fn byte(input: &mut &[u8]) -> ReadResult<u8> {
    let (&first, rest) = input.split_first().ok_or(MalformedError::Truncated)?;
    *input = rest;
    Ok(first)
}

/// The next `count` bytes.
pub(crate) fn take<'a>(input: &mut &'a [u8], count: usize) -> ReadResult<&'a [u8]> {
    let (taken, rest) = input
        .split_at_checked(count)
        .ok_or(MalformedError::Truncated)?;
    *input = rest;
    Ok(taken)
}

/// The value of `width` bytes that `split` reads from the front of the input.
pub(crate) fn value<T>(
    input: &mut &[u8],
    width: usize,
    split: fn(&[u8]) -> Option<(T, &[u8])>,
) -> ReadResult<T> {
    match split(input) {
        Some((value, rest)) => {
            *input = rest;
            Ok(value)
        }
        None if input.len() < width => Err(MalformedError::Truncated),
        None => Err(MalformedError::Field),
    }
}

/// A byte that `from` gives a meaning.
pub(crate) fn field<T>(input: &mut &[u8], from: fn(u8) -> Option<T>) -> ReadResult<T> {
    from(byte(input)?).ok_or(MalformedError::Field)
}

/// `N` fields, each read by `item`.
pub(crate) fn array<T: Copy, const N: usize>(
    input: &mut &[u8],
    item: fn(&mut &[u8]) -> ReadResult<T>,
) -> ReadResult<[T; N]> {
    const { assert!(N > 0) };
    let mut out = [item(input)?; N];
    for slot in out.iter_mut().skip(1) {
        *slot = item(input)?;
    }
    Ok(out)
}

/// A 7-bit data byte.
pub(crate) fn u7(input: &mut &[u8]) -> ReadResult<U7> {
    value(input, 1, U7::split_first)
}

/// `N` data bytes.
pub(crate) fn u7s<const N: usize>(input: &mut &[u8]) -> ReadResult<[U7; N]> {
    value(input, N, U7::split_first_chunk)
}

/// A 14-bit value.
pub(crate) fn u14(input: &mut &[u8]) -> ReadResult<U14> {
    value(input, 2, U14::split_first_le_bytes)
}

/// A 14-bit value sent most significant byte first.
pub(crate) fn u14_msb_first(input: &mut &[u8]) -> ReadResult<U14> {
    value(input, 2, U14::split_first_be_bytes)
}

/// A 21-bit value.
pub(crate) fn u21(input: &mut &[u8]) -> ReadResult<U21> {
    value(input, 3, U21::split_first_le_bytes)
}

/// A 28-bit value.
pub(crate) fn u28(input: &mut &[u8]) -> ReadResult<U28> {
    value(input, 4, U28::split_first_le_bytes)
}

/// A manufacturer id of one byte or three.
pub(crate) fn manufacturer(input: &mut &[u8]) -> ReadResult<ManufacturerId> {
    let width = ManufacturerId::wire_len(input.first().copied().unwrap_or_default());
    value(input, width, ManufacturerId::split_first)
}
