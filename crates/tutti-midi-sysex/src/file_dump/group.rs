//! The 8-bit to 7-bit packing of a File Dump data packet (M1 p.42): a group of up to seven file
//! bytes is a sign byte, the first file byte's sign in bit 6, and each byte's low seven bits.

use tutti_ump::U7;

use crate::bits::{Bits, has_sign, with_sign};

/// The sign bit of the sign byte for the file byte at `place` in its group (`0` to `6`): the
/// first byte's is bit 6.
const SIGN_BITS: [u8; 7] = [6, 5, 4, 3, 2, 1, 0];

fn sign_bit(place: usize) -> u8 {
    SIGN_BITS[place]
}

/// The sign byte of `group`, at most seven file bytes.
pub(super) fn signs(group: &[u8]) -> U7 {
    group
        .iter()
        .enumerate()
        .fold(Bits::zero(), |bits, (place, &byte)| {
            bits.with_flag(sign_bit(place), has_sign(byte))
        })
        .byte()
}

/// The file byte at `place` of a group with sign byte `signs` and low seven bits `low`.
pub(super) fn file_byte(signs: U7, place: usize, low: U7) -> u8 {
    with_sign(low, Bits::of(signs).flag(sign_bit(place)))
}
