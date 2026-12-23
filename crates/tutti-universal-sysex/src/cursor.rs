//! [`Cursor`]: a message's payload bytes read field by field, for the grammars whose bodies are
//! counted lists and bounded text rather than a fixed sequence of `winnow` parsers.

use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};

use crate::read::{ReadResult, ended_error};
use winnow::error::{ContextError, ErrMode};

/// The unread bytes of a payload. A read past the end leaves the cursor marked as ended, which
/// [`run`] reports as a message that ends inside its body.
pub(crate) struct Cursor<'a> {
    bytes: &'a [u8],
    ended: bool,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            ended: false,
        }
    }

    /// The next data byte; `None` at the end or for a byte with its top bit set.
    pub(crate) fn u7(&mut self) -> Option<U7> {
        let Some((&byte, rest)) = self.bytes.split_first() else {
            self.ended = true;
            return None;
        };
        self.bytes = rest;
        U7::new(byte)
    }

    /// A 14-bit value sent least significant byte first.
    pub(crate) fn u14_le(&mut self) -> Option<U14> {
        let lsb = self.u7()?;
        let msb = self.u7()?;
        Some(U14::from_msb_lsb(msb, lsb))
    }

    /// A 14-bit value sent most significant byte first.
    pub(crate) fn u14_be(&mut self) -> Option<U14> {
        let msb = self.u7()?;
        let lsb = self.u7()?;
        Some(U14::from_msb_lsb(msb, lsb))
    }

    /// A manufacturer id of one byte or three.
    pub(crate) fn manufacturer(&mut self) -> Option<ManufacturerId> {
        let len = self
            .bytes
            .first()
            .map_or(1, |&first| ManufacturerId::wire_len(first));
        ManufacturerId::split_first(self.take(len)?).map(|(id, _)| id)
    }

    /// The next `count` bytes.
    pub(crate) fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        if self.bytes.len() < count {
            self.ended = true;
            return None;
        }
        let (taken, rest) = self.bytes.split_at(count);
        self.bytes = rest;
        Some(taken)
    }

    /// Every byte left.
    pub(crate) fn rest(&mut self) -> &'a [u8] {
        core::mem::take(&mut self.bytes)
    }

    /// The bytes left, unread.
    pub(crate) fn remaining(&self) -> &'a [u8] {
        self.bytes
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// `read` over the bytes of `input`, which it leaves at what `read` left unread; a `None` is a
/// failed read, labelled as the message ending when `read` ran out of bytes.
pub(crate) fn run<T>(
    input: &mut &[u8],
    read: impl FnOnce(&mut Cursor<'_>) -> Option<T>,
) -> ReadResult<T> {
    let mut cursor = Cursor::new(input);
    match read(&mut cursor) {
        Some(value) => {
            *input = cursor.bytes;
            Ok(value)
        }
        None if cursor.ended => Err(ended_error()),
        None => Err(ErrMode::Backtrack(ContextError::new())),
    }
}
