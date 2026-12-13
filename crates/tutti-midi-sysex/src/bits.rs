//! [`Bits`]: a data byte as flags and fields, the one place a flag byte is shifted or masked.

use tutti_ump::U7;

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
