//! [`Bits`]: a data byte as flags and fields, the one place a flag byte is shifted or masked.

use tutti_ump::{U4, U7, U14};

/// A data byte read as flags (one bit) and fields (a run of bits), and built the same way. A
/// field kind's codec is written once over it, and the reader and the writer both call that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bits(u8);

/// The `width` low bits.
const fn low_mask(width: u8) -> u8 {
    (1 << width) - 1
}

#[cfg(test)]
mod tests;

impl Bits {
    /// The bits of `byte`.
    pub(crate) const fn of(byte: U7) -> Self {
        Self(byte.get())
    }

    /// No bit set.
    pub(crate) const fn zero() -> Self {
        Self(0)
    }

    /// Bit `bit`.
    pub(crate) const fn flag(self, bit: u8) -> bool {
        self.0 >> bit & 1 != 0
    }

    /// The `width` bits from `low` up, as a number.
    pub(crate) const fn field(self, low: u8, width: u8) -> u8 {
        self.0 >> low & low_mask(width)
    }

    /// Whether any of the `width` bits from `low` up is set.
    pub(crate) const fn any(self, low: u8, width: u8) -> bool {
        self.field(low, width) != 0
    }

    /// These bits with bit `bit` set when `on`.
    #[must_use]
    pub(crate) const fn with_flag(self, bit: u8, on: bool) -> Self {
        Self(self.0 | (on as u8) << bit)
    }

    /// These bits with `value`, kept to `width` bits, from `low` up.
    #[must_use]
    pub(crate) const fn with_field(self, low: u8, width: u8, value: u8) -> Self {
        Self(self.0 | (value & low_mask(width)) << low)
    }

    /// The data byte.
    pub(crate) const fn byte(self) -> U7 {
        U7::masked(self.0)
    }
}

/// A byte of eight bits as its two nibbles, low first: how a character rides in the MTC
/// user bits and the cueing information (MIDI Time Code spec).
pub(crate) const fn nibbles_of(byte: u8) -> [U4; 2] {
    [U4::masked(byte), U4::masked(byte >> 4)]
}

/// The byte of two nibbles: the inverse of [`nibbles_of`].
pub(crate) const fn byte_of_nibbles(low: U4, high: U4) -> u8 {
    low.get() | high.get() << 4
}

/// A count a caller keeps within a data byte, at most 127: a larger one saturates at 127.
pub(crate) const fn count_byte(count: usize) -> U7 {
    if count > 0x7F {
        U7::MAX
    } else {
        U7::masked(count.to_le_bytes()[0])
    }
}

/// The byte of a File Dump data byte's seven low bits and its sign: the top bit set when
/// `sign` (M1 p.42).
pub(crate) const fn with_sign(low: U7, sign: bool) -> u8 {
    low.get() | (sign as u8) << 7
}

/// The seven low bits of a file byte, as a data byte.
pub(crate) const fn low_seven(byte: u8) -> U7 {
    U7::masked(byte)
}

/// Whether a file byte has its top bit, which a data byte cannot carry.
pub(crate) const fn has_sign(byte: u8) -> bool {
    byte >> 7 != 0
}

/// The `N` data bytes of `value`, least significant first, seven bits each; the bits past
/// `7 * N` are dropped.
pub(crate) fn le7_bytes<const N: usize>(value: u64) -> [U7; N] {
    core::array::from_fn(|place| U7::masked(u8::try_from(value >> (7 * place) & 0x7F).unwrap_or(0)))
}

/// The value of `bytes`, least significant first, seven bits each.
pub(crate) fn from_le7_bytes(bytes: &[U7]) -> u64 {
    bytes.iter().enumerate().fold(0, |value, (place, byte)| {
        value | u64::from(byte.get()) << (7 * place)
    })
}

/// A sample word of `bits` significant bits, right-justified, from the `bytes` that carry it
/// left-justified, most significant first, seven bits each (M1 p.39).
pub(crate) fn unpack_word(bytes: &[U7], bits: u8) -> u32 {
    let packed = bytes
        .iter()
        .fold(0u32, |acc, byte| acc << 7 | u32::from(byte.get()));
    packed >> padding(bytes.len(), bits)
}

/// Writes `word`, `bits` significant bits right-justified, left-justified into `out`, most
/// significant byte first, seven bits each; `false`, leaving `out` as it was, when `word` has
/// a bit above `bits`.
pub(crate) fn pack_word(word: u32, bits: u8, out: &mut [U7]) -> bool {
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

/// A value of up to 17 bits as its top three bits and its low fourteen (MMC speed mantissa,
/// RP-013 p.11).
pub(crate) fn split_fourteen(value: u32) -> (u8, U14) {
    let low = U14::masked(u16::try_from(value & 0x3FFF).unwrap_or(0));
    (u8::try_from(value >> 14 & 0x7).unwrap_or(0), low)
}

/// The value of its top bits `high` over the fourteen bits `low`: the inverse of
/// [`split_fourteen`].
pub(crate) fn join_fourteen(high: u8, low: U14) -> u32 {
    u32::from(high) << 14 | u32::from(low.get())
}

/// Whether `value` fits in `bytes` data bytes of seven bits each.
pub(crate) fn fits_in_bytes(value: u32, bytes: u8) -> bool {
    u64::from(value) >> (7 * u32::from(bytes)) == 0
}
