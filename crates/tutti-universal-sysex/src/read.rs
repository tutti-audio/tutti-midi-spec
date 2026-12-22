//! The field readers every Universal System Exclusive grammar is built from, over a message's
//! payload bytes: a 7-bit data byte, and a 14-bit, a 21-bit and a 28-bit value sent least significant byte
//! first (M1 p.40, p.57; p.36), as [`winnow`] parsers.

use winnow::Parser;
use winnow::error::{AddContext, ContextError, ErrMode, StrContext};
use winnow::stream::Stream;
use winnow::token::{any, take};

use tutti_midi1::data_types::U28;
use tutti_midi1::{U7, U14, data_types::U21};

/// The result of a field reader: the value, or a failed read that [`winnow`] backtracks over.
pub(crate) type ReadResult<T> = winnow::ModalResult<T, ContextError>;

/// A 7-bit data byte as a [`U7`].
///
/// # Errors
///
/// A failed read, backtracking, when the input is empty or the byte has its top bit set.
pub(crate) fn u7(input: &mut &[u8]) -> ReadResult<U7> {
    ended(input)?;
    any.verify_map(U7::new).parse_next(input)
}

/// The label a failed read carries when the message ended where a data byte was due.
pub(crate) const ENDED: &str = "message ended";

/// A failed read labelled [`ENDED`] when `input` has no byte left.
pub(crate) fn ended(input: &&[u8]) -> ReadResult<()> {
    if input.is_empty() {
        Err(ErrMode::Backtrack(ContextError::new().add_context(
            input,
            &input.checkpoint(),
            StrContext::Label(ENDED),
        )))
    } else {
        Ok(())
    }
}

/// A 14-bit value sent least significant byte first (M1 p.40, p.57).
///
/// # Errors
///
/// A failed read, backtracking, when either byte is missing or has its top bit set.
pub(crate) fn u14(input: &mut &[u8]) -> ReadResult<U14> {
    (u7, u7)
        .map(|(lsb, msb)| U14::from_msb_lsb(msb, lsb))
        .parse_next(input)
}

/// A 21-bit value sent least significant byte first (M1 p.36, Sample Dump `ff ff ff`).
///
/// # Errors
///
/// A failed read, backtracking, when a byte is missing or has its top bit set.
pub(crate) fn u21(input: &mut &[u8]) -> ReadResult<U21> {
    ended(input)?;
    take(3usize)
        .verify_map(|bytes: &[u8]| U21::from_le_bytes([bytes[0], bytes[1], bytes[2]]))
        .parse_next(input)
}

/// A 28-bit value sent least significant byte first (M1 p.46, File Dump lengths).
///
/// # Errors
///
/// A failed read, backtracking, when a byte is missing or has its top bit set.
pub(crate) fn u28(input: &mut &[u8]) -> ReadResult<U28> {
    ended(input)?;
    take(4usize)
        .verify_map(|bytes: &[u8]| U28::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .parse_next(input)
}

/// The failed read of a message that ended where a field was due: [`ENDED`]-labelled.
pub(crate) fn ended_error() -> ErrMode<ContextError> {
    let mut error = ContextError::new();
    error.push(StrContext::Label(ENDED));
    ErrMode::Backtrack(error)
}
