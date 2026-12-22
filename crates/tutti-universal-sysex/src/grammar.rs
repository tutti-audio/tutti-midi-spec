//! How a Universal message grammar says what it recognised.
//!
//! A parser reads the sub-IDs that name a message and then its body. A sub-ID that is none of
//! the grammar's backtracks (the message is [`Unrecognized`](crate::universal::Read::Unrecognized),
//! and a receiver ignores it, M1); once a sub-ID is one it reads, any failure is a cut (the
//! message is [`Malformed`](crate::universal::Read::Malformed)). So the sub-IDs are written once,
//! in the parsers, and nothing else lists them.

use winnow::Parser;
use winnow::error::ErrMode;
use winnow::token::literal;

use crate::read::{ReadResult, u7};
use crate::universal::Checksum;

/// What a message read, and the checksum it carried, if its kind has one to check.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Parsed<T> {
    pub(crate) message: T,
    pub(crate) checksum: Option<Checksum>,
}

impl<T> Parsed<T> {
    /// A message that carries no checksum.
    pub(crate) fn unchecked(message: T) -> Self {
        Self {
            message,
            checksum: None,
        }
    }

    /// A message and the checksum it carried.
    pub(crate) fn checked(message: T, checksum: Checksum) -> Self {
        Self {
            message,
            checksum: Some(checksum),
        }
    }

    /// The same read, of another type.
    pub(crate) fn map<U>(self, f: impl FnOnce(T) -> U) -> Parsed<U> {
        Parsed {
            message: f(self.message),
            checksum: self.checksum,
        }
    }
}

/// The result of a body whose sub-IDs matched: a failure inside it is a cut, and `None` (the
/// sub-ID that was read is not one of the grammar's) backtracks.
pub(crate) fn recognised<T>(body: ReadResult<Option<T>>) -> ReadResult<T> {
    match body.map_err(ErrMode::cut)? {
        Some(read) => Ok(read),
        None => Err(ErrMode::Backtrack(winnow::error::ContextError::new())),
    }
}

/// The failure of a sub-ID that is none of the grammar's: the message is not one this crate reads.
pub(crate) fn unrecognised<T>() -> ReadResult<T> {
    Err(ErrMode::Backtrack(winnow::error::ContextError::new()))
}

/// Makes a failure a cut: the input was recognised, so it is malformed.
pub(crate) fn committed<T>(read: ReadResult<T>) -> ReadResult<T> {
    read.map_err(ErrMode::cut)
}

/// A message of sub-ID#1 `first` whose sub-ID#2 `body` is told: a message that ends before its
/// sub-ID#2 is cut, a sub-ID#2 `body` gives `None` for backtracks, and a body that fails is cut.
pub(crate) fn family<T>(
    first: u8,
    mut body: impl FnMut(&mut &[u8], u8) -> ReadResult<Option<T>>,
) -> impl FnMut(&mut &[u8]) -> ReadResult<T> {
    move |input: &mut &[u8]| {
        literal(first).parse_next(input)?;
        let second = committed(u7.parse_next(input))?;
        recognised(body(input, second.get()))
    }
}
