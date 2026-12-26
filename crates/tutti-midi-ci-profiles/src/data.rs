//! The data bytes of a Profile's Details bitmaps, and what is wrong with data that is not one.
//!
//! A Details bitmap is `D0` upward, seven bits to a data byte and the first byte the lowest
//! (M2-121 Table 5, M2-123 Table 21, M2-125 Table 11), so a bitmap of `N` bytes is a number of
//! `7 * N` bits. [`Bitmap`] is the one place a bit position becomes a byte and a shift.

use tutti_midi1::data_format::first_non_seven_bit;
use tutti_midi1::data_types::DataBytes;

/// The data bits of one byte of a Details bitmap.
const BITS_PER_BYTE: u32 = 7;

/// The most bytes a [`Bitmap`] holds: nine, 63 bits.
const MAX_BYTES: usize = 9;

/// What is wrong with the bytes of a device's answer about a Profile.
///
/// The bytes have the wrong length, or a byte has its top bit set (which no data byte may, M2-101
/// section 3.1), or a bit that the specification keeps unused is set, or a value is one it does not
/// define. They are the data of a Reply to Profile Details Inquiry (M2-101 section 7.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum DataError {
    /// The data is not the length the Inquiry Target defines.
    #[error("{got} bytes of data, not {expected}")]
    Length {
        /// The number of bytes the Inquiry Target defines.
        expected: usize,
        /// The number of bytes received.
        got: usize,
    },
    /// A byte has its top bit set, which no data byte has (M2-101 §3.1).
    #[error("data byte {index} is not a 7-bit value")]
    NotSevenBit {
        /// The byte, from 0 in the data.
        index: usize,
    },
    /// A bit the specification reserves is set.
    #[error("reserved bits {bits:#x} are set")]
    ReservedBits {
        /// The reserved bits that are set, bit 0 the lowest of the bitmap.
        bits: u64,
    },
    /// A byte is no value the specification defines for it.
    #[error("data byte {index} is {value:#04x}, which is undefined")]
    Undefined {
        /// The byte, from 0 in the data.
        index: usize,
        /// Its value.
        value: u8,
    },
}

/// A Details bitmap: bit `n` is `D(n % 7)` of byte `n / 7`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Bitmap(u64);

impl Bitmap {
    /// The bitmap of `bits`, bit 0 the lowest.
    pub(crate) const fn new(bits: u64) -> Self {
        Self(bits)
    }

    /// The bits, bit 0 the lowest.
    pub(crate) const fn bits(self) -> u64 {
        self.0
    }

    /// Whether bit `n` is set.
    pub(crate) const fn is_set(self, n: u32) -> bool {
        self.0 >> n & 1 == 1
    }

    /// The `N` data bytes of the bitmap; it has no bit past them.
    pub(crate) fn to_bytes<const N: usize>(self) -> [u8; N] {
        const { assert!(N <= MAX_BYTES) };
        DataBytes::to_le_bytes_masked(self.0)
    }

    /// The bitmap of the `N` data bytes `bytes`, whose defined bits are `defined`.
    ///
    /// # Errors
    ///
    /// [`DataError::Length`] unless `bytes` has `N`, [`DataError::NotSevenBit`] for a byte with
    /// its top bit set and [`DataError::ReservedBits`] for a bit outside `defined`.
    pub(crate) fn read<const N: usize>(bytes: &[u8], defined: u64) -> Result<Self, DataError> {
        const { assert!(N <= MAX_BYTES) };
        let bytes: &[u8; N] = bytes.try_into().map_err(|_| DataError::Length {
            expected: N,
            got: bytes.len(),
        })?;
        if let Some(index) = first_non_seven_bit(bytes) {
            return Err(DataError::NotSevenBit { index });
        }
        let mut shifts = (0..).map(|at| BITS_PER_BYTE * at);
        let bits = bytes.iter().fold(0, |bits, &byte| {
            bits | u64::from(byte) << shifts.next().unwrap_or(0)
        });
        match bits & !defined {
            0 => Ok(Self(bits)),
            bits => Err(DataError::ReservedBits { bits }),
        }
    }
}

/// The bitmap of `flags`, the first being bit 0.
impl<const N: usize> From<[bool; N]> for Bitmap {
    fn from(flags: [bool; N]) -> Self {
        Self(
            flags
                .into_iter()
                .zip(0..)
                .fold(0, |bits, (on, n)| bits | u64::from(on) << n),
        )
    }
}

#[cfg(test)]
mod tests;
