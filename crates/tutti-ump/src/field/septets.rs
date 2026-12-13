//! Values carried in runs of 7-bit data bytes: the little-endian septets of a number, and a
//! sample word packed left-justified into whole septets.

use crate::{U4, U7};

impl U4 {
    /// The two nibbles of `byte`, low first: how a character rides in the MIDI Time Code user
    /// bits and cueing information (M1, MIDI Time Code).
    #[must_use]
    pub const fn nibbles_of(byte: u8) -> [Self; 2] {
        [Self::masked(byte), Self::masked(byte >> 4)]
    }

    /// The byte of two nibbles, `low` then `high`: the inverse of [`nibbles_of`](Self::nibbles_of).
    #[must_use]
    pub const fn byte_of(low: Self, high: Self) -> u8 {
        low.get() | high.get() << 4
    }
}

impl U7 {
    /// The byte of this value in its seven low bits and `top` as its top bit: how a File Dump
    /// data byte carries its sign (M1, File Dump).
    #[must_use]
    pub const fn with_top_bit(self, top: bool) -> u8 {
        self.get() | (top as u8) << 7
    }

    /// Whether `byte` has its top bit, which a data byte cannot carry.
    #[must_use]
    pub const fn has_top_bit(byte: u8) -> bool {
        byte >> 7 != 0
    }
}

/// The `N` data bytes of `value`, least significant first, seven bits each (the order of the
/// MIDI Tuning and Sample Dump numbers, M1); the bits past `7 * N` are dropped.
///
/// ```
/// use tutti_ump::{U7, le7_bytes};
///
/// let bytes: [U7; 3] = le7_bytes(0x1F_FFFF);
/// assert_eq!(bytes, [U7::MAX; 3]);
/// ```
#[must_use]
pub fn le7_bytes<const N: usize>(value: u64) -> [U7; N] {
    core::array::from_fn(|place| U7::masked(u8::try_from(value >> (7 * place) & 0x7F).unwrap_or(0)))
}

/// The value of `bytes`, least significant first, seven bits each: the inverse of
/// [`le7_bytes`]. At most nine bytes fit a `u64`; the bits past 64 are dropped.
#[must_use]
pub fn le7_value(bytes: &[U7]) -> u64 {
    bytes.iter().enumerate().fold(0, |value, (place, byte)| {
        value
            | u64::from(byte.get())
                .checked_shl(7 * place as u32)
                .unwrap_or(0)
    })
}

/// Whether `value` fits in `bytes` data bytes of seven bits each.
#[must_use]
pub fn fits_in_septets(value: u32, bytes: u8) -> bool {
    u64::from(value) >> (7 * u32::from(bytes)) == 0
}

/// A sample word of `bits` significant bits, right-justified, from the `bytes` that carry it
/// left-justified, most significant first, seven bits each (M1, Sample Dump Data Packet:
/// "the data is left justified within the 7-bit bytes", the unused low bits zero).
#[must_use]
pub fn unpack_word(bytes: &[U7], bits: u8) -> u32 {
    let packed = bytes
        .iter()
        .fold(0u32, |acc, byte| acc << 7 | u32::from(byte.get()));
    packed >> padding(bytes.len(), bits)
}

/// Writes `word`, `bits` significant bits right-justified, left-justified into `out`, most
/// significant byte first, seven bits each; `false`, leaving `out` as it was, when `word` has a
/// bit above `bits`: the inverse of [`unpack_word`].
pub fn pack_word(word: u32, bits: u8, out: &mut [U7]) -> bool {
    if word >> bits != 0 {
        return false;
    }
    let packed = word << padding(out.len(), bits);
    let width = out.len();
    for (place, slot) in out.iter_mut().enumerate() {
        *slot = U7::masked(u8::try_from(packed >> (7 * (width - 1 - place)) & 0x7F).unwrap_or(0));
    }
    true
}

/// The unused low bits of the `bytes` that carry a word of `bits` bits.
const fn padding(bytes: usize, bits: u8) -> u32 {
    7 * (bytes as u32) - bits as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seven(raw: &[u8]) -> Vec<U7> {
        raw.iter().map(|&byte| U7::new(byte).unwrap()).collect()
    }

    /// A 16-bit word 0x8001 in three septets is left-justified with five zero bits below it.
    /// Spec: m1/sample-dump/data-packet#1
    #[test]
    fn a_sixteen_bit_word_is_left_justified_in_three_septets() {
        let mut out = [U7::MIN; 3];
        assert!(pack_word(0x8001, 16, &mut out));
        assert_eq!(out.to_vec(), seven(&[0x40, 0x00, 0x20]));
        assert_eq!(unpack_word(&out, 16), 0x8001);
        assert!(
            !pack_word(0x1_0000, 16, &mut out),
            "a bit above the word is refused"
        );
    }

    /// Septets are least significant first: 0x1234 over three bytes is 34 24 00.
    /// Spec: m1/tuning/frequency#1
    #[test]
    fn septets_run_least_significant_first() {
        let bytes: [U7; 3] = le7_bytes(0x1234);
        assert_eq!(bytes.to_vec(), seven(&[0x34, 0x24, 0x00]));
        assert_eq!(le7_value(&bytes), 0x1234);
        assert!(fits_in_septets(0x3FFF, 2));
        assert!(!fits_in_septets(0x4000, 2));
    }

    /// A nibble pair is low first, and a data byte's top bit is the sign.
    /// Spec: m1/mtc/user-bits#1, m1/file-dump#1
    #[test]
    fn nibbles_are_low_first_and_the_top_bit_is_the_sign() {
        let [low, high] = U4::nibbles_of(0xA5);
        assert_eq!((low.get(), high.get()), (5, 0xA));
        assert_eq!(U4::byte_of(low, high), 0xA5);
        assert_eq!(U7::new(0x41).unwrap().with_top_bit(true), 0xC1);
        assert!(U7::has_top_bit(0xC1) && !U7::has_top_bit(0x41));
    }
}
