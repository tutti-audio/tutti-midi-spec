//! How a Universal message grammar says what it recognised.
//!
//! A grammar is told the message's sub-ID#1 by the match that chose it, and reads the rest. It
//! gives `Ok(None)` for a sub-ID#2 that is none of its own (the message is
//! [`Unrecognized`](crate::universal::Read::Unrecognized), and a receiver ignores it, M1); once
//! the sub-IDs are ones it reads, any failure is an error (the message is
//! [`Malformed`](crate::universal::Read::Malformed)). So each sub-ID is written once, in the
//! match that reads it, and nothing else lists them.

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
