//! The two field readers the MIDI-CI grammars are built from: a 7-bit data byte and a 14-bit
//! value sent least significant byte first, as [`winnow`] parsers over a message's bytes.

use winnow::Parser;
use winnow::error::ContextError;
use winnow::token::any;

use tutti_midi1::{U7, U14};

/// The result of a field reader: the value, or a failed read that [`winnow`] backtracks over.
pub(super) type ReadResult<T> = winnow::ModalResult<T, ContextError>;

/// A 7-bit data byte as a [`U7`]; a failed read when the input is empty or the byte has its top
/// bit set.
pub(super) fn u7(input: &mut &[u8]) -> ReadResult<U7> {
    any.verify_map(U7::new).parse_next(input)
}

/// A 14-bit value sent least significant byte first; a failed read when either byte is missing
/// or has its top bit set.
pub(super) fn u14(input: &mut &[u8]) -> ReadResult<U14> {
    (u7, u7)
        .map(|(lsb, msb)| U14::from_msb_lsb(msb, lsb))
        .parse_next(input)
}
