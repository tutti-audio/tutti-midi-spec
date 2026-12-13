//! Wire-width integers: a value of a stated range, so a field cannot hold one
//! the packet cannot carry.
//!
//! The public constructor refuses a value out of range, and no constructor
//! stores one. The codec builds a bit-width field from bits it has just masked,
//! through `masked`; a bounded value out of range it reads as a `Field::Reserved`.

mod bounded_text;
pub(crate) mod ci_version;
mod form;
mod protocol;
mod reserved;
pub(crate) mod scale;

pub use bounded_text::{BoundedText, BoundedTextError};
pub use ci_version::CiVersion;
pub use form::Form;
pub use protocol::Protocol;
pub use reserved::{Field, Reserved};

use tutti_midi1::Septets;
use tutti_units::Unit;

/// A 4-bit value: an MDS id, a chord degree.
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 4))]
pub struct U4(u8);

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

/// A 28-bit value (`0..=0x0FFF_FFFF`): a MIDI-CI MUID, a 28-bit size.
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 28))]
pub struct U28(u32);

impl U28 {
    /// The four 7-bit wire bytes, least significant first.
    #[inline]
    #[must_use]
    pub const fn to_le7(self) -> [u8; 4] {
        Septets::masked_le7(self.0 as u64)
    }

    /// The value of a length, or `None` above 28 bits.
    #[inline]
    #[must_use]
    pub const fn from_len(len: usize) -> Option<Self> {
        if len <= Self::MAX.0 as usize {
            Some(Self(len as u32))
        } else {
            None
        }
    }

    /// The value of four 7-bit wire bytes, least significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_le7(bytes: [u8; 4]) -> Option<Self> {
        match Septets::from_le7_array(bytes) {
            Some(septets) => Self::new(septets.get() as u32),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{U4, U28};

    #[test]
    fn a_u28_is_four_seven_bit_bytes_least_significant_first() {
        assert_eq!(U28::new(0x0FFF_FFFF).unwrap().to_le7(), [0x7F; 4]);
        assert_eq!(U28::new(1 << 21).unwrap().to_le7(), [0, 0, 0, 1]);
        assert_eq!(
            U28::from_le7([1, 2, 3, 4]),
            Some(U28::new(1 | 2 << 7 | 3 << 14 | 4 << 21).unwrap())
        );
        assert_eq!(U28::new(0x1000_0000), None);
        for at in 0..4 {
            let mut bytes = [0u8; 4];
            bytes[at] = 0x80;
            assert_eq!(U28::from_le7(bytes), None);
        }
    }

    #[test]
    fn a_length_is_refused_above_the_28_bit_width() {
        assert_eq!(U28::from_len(0x0FFF_FFFF), Some(U28::MAX));
        assert_eq!(U28::from_len(0x1000_0000), None);
    }

    /// A nibble pair is low first.
    /// Spec: m1/mtc/user-bits#1
    #[test]
    fn nibbles_are_low_first() {
        let [low, high] = U4::nibbles_of(0xA5);
        assert_eq!((low.get(), high.get()), (5, 0xA));
        assert_eq!(U4::byte_of(low, high), 0xA5);
    }
}
