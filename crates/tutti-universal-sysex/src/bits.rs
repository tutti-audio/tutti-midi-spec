//! [`Bits`]: a data byte as flags and fields, the one place a flag byte is shifted or masked; and the
//! checksums, which the reader and the writer both compute.

use tutti_midi1::{U7, U14};

/// A data byte read as flags (one bit) and fields (a sequence of bits), and built the same way. A
/// field kind's codec is written once over it, and the reader and the writer both call that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bits(u8);

/// The `width` low bits.
const fn low_mask(width: u8) -> u8 {
    (1 << width) - 1
}

/// The checksum a dump ends with: the XOR of `bytes`, every byte before it, in seven bits.
pub(crate) fn xor(bytes: impl Iterator<Item = u8>) -> U7 {
    U7::masked(bytes.fold(0, |sum, byte| sum ^ byte))
}

/// The checksum a MIDI Visual Control data set ends with: the byte that makes `bytes` and itself
/// sum to zero in their low seven bits (RP-050 section 2.3.2).
pub(crate) fn address_sum(bytes: impl Iterator<Item = u8>) -> U7 {
    U7::masked(bytes.fold(0, u8::wrapping_add).wrapping_neg())
}

#[cfg(test)]
mod tests;

impl Bits {
    /// The bits of `byte`.
    pub(crate) const fn new(byte: U7) -> Self {
        Self(byte.get())
    }

    /// No bit set.
    pub(crate) const fn zero() -> Self {
        Self(0)
    }

    /// Bit `bit`.
    pub(crate) const fn is_set(self, bit: u8) -> bool {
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

/// A count a caller keeps within a data byte, at most 127: a larger one saturates at 127.
pub(crate) const fn count_byte(count: usize) -> U7 {
    if count > 0x7F {
        U7::MAX
    } else {
        U7::masked(count.to_le_bytes()[0])
    }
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
