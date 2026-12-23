//! The field readers the MIDI-CI grammars are built from. Each reads one field from the front of
//! a message's bytes and leaves the input after it, or gives `None` when the message ends before
//! the field does or a data byte of it has its top bit set.

use tutti_midi1::{U7, U14};

/// The next byte.
pub(super) fn byte(input: &mut &[u8]) -> Option<u8> {
    let (&first, rest) = input.split_first()?;
    *input = rest;
    Some(first)
}

/// The next `N` bytes.
pub(super) fn array<const N: usize>(input: &mut &[u8]) -> Option<[u8; N]> {
    let (&bytes, rest) = input.split_first_chunk()?;
    *input = rest;
    Some(bytes)
}

/// The next `count` bytes.
pub(super) fn take<'a>(input: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (taken, rest) = input.split_at_checked(count)?;
    *input = rest;
    Some(taken)
}

/// A 7-bit data byte.
pub(super) fn u7(input: &mut &[u8]) -> Option<U7> {
    let (value, rest) = U7::split_first(input)?;
    *input = rest;
    Some(value)
}

/// A 14-bit value sent least significant byte first.
pub(super) fn u14(input: &mut &[u8]) -> Option<U14> {
    let (value, rest) = U14::split_first_le_bytes(input)?;
    *input = rest;
    Some(value)
}

/// A 14-bit length and that many bytes.
pub(super) fn counted<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = u14(input)?;
    take(input, usize::from(len.get()))
}
