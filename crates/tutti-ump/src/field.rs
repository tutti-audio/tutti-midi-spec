//! Wire-width integers: a value of a stated range, so a field cannot hold one
//! the packet cannot carry.
//!
//! The public constructor refuses a value out of range, and no constructor
//! stores one. The codec builds a bit-width field from bits it has just masked,
//! through `masked`; a bounded value out of range it reads as a `Field::Reserved`.

mod bounded_text;
pub(crate) mod ci_version;
mod form;
mod manufacturer;
mod protocol;
mod reserved;
pub(crate) mod scale;
mod septets;

pub use bounded_text::{BoundedText, BoundedTextError};
pub use ci_version::CiVersion;
pub use form::Form;
pub use manufacturer::{ManufacturerBytesError, ManufacturerId};
pub use protocol::Protocol;
pub use reserved::{Field, Reserved};
pub use septets::{fits_in_septets, le7_bytes, le7_value, pack_word, unpack_word};

use tutti_units::Unit;

/// A 4-bit value: an MDS id, a chord degree.
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 4))]
pub struct U4(u8);

/// A 7-bit data byte (`0..=127`): a velocity, a pressure, a program, a
/// controller value, a SysEx byte.
#[repr(transparent)]
#[derive(
    Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, bytemuck::NoUninit, Unit,
)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 7))]
pub struct U7(u8);

/// A 14-bit value (`0..=16383`): a MIDI 1.0 pitch bend, a song position.
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 14))]
pub struct U14(u16);

/// A 21-bit value (`0..=0x1F_FFFF`): three 7-bit data bytes, as a MIDI Tuning
/// frequency, a Sample Dump period, length or loop point, or a channel mask
/// carries one (M1).
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 21))]
pub struct U21(u32);

/// A 28-bit value (`0..=0x0FFF_FFFF`): a MIDI-CI MUID, a 28-bit size.
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 28))]
pub struct U28(u32);

impl U14 {
    /// `0x2000`, a pitch bend at rest (M1).
    pub const CENTER: Self = Self::new(0x2000).unwrap();

    /// The value whose upper seven bits are `msb` and lower seven `lsb`: the
    /// inverse of [`msb`](Self::msb) and [`lsb`](Self::lsb).
    #[inline]
    #[must_use]
    pub const fn from_halves(msb: U7, lsb: U7) -> Self {
        Self((msb.get() as u16) << 7 | lsb.get() as u16)
    }

    /// The upper seven bits: the second data byte of a pitch bend or a song
    /// position.
    #[inline]
    #[must_use]
    pub const fn msb(self) -> U7 {
        U7::masked((self.0 >> 7) as u8)
    }

    /// The lower seven bits: the first data byte.
    #[inline]
    #[must_use]
    pub const fn lsb(self) -> U7 {
        U7::masked((self.0 & 0x7F) as u8)
    }

    /// The two 7-bit wire bytes, least significant first (the MIDI-CI and
    /// MIDI Tuning order).
    #[inline]
    #[must_use]
    pub const fn to_le7(self) -> [u8; 2] {
        [self.lsb().get(), self.msb().get()]
    }

    /// The value of a length, or `None` above 14 bits.
    #[inline]
    #[must_use]
    pub const fn from_len(len: usize) -> Option<Self> {
        if len <= Self::MAX.0 as usize {
            Some(Self(len as u16))
        } else {
            None
        }
    }

    /// The value of two 7-bit wire bytes, least significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_le7(bytes: [u8; 2]) -> Option<Self> {
        match (U7::new(bytes[0]), U7::new(bytes[1])) {
            (Some(lsb), Some(msb)) => Some(Self::from_halves(msb, lsb)),
            _ => None,
        }
    }
}

impl U21 {
    /// The three 7-bit wire bytes, least significant first (the order of the
    /// Sample Dump Standard's `ff ff ff`, "LSB first", M1 p.36).
    #[inline]
    #[must_use]
    pub const fn to_le7(self) -> [u8; 3] {
        [
            (self.0 & 0x7F) as u8,
            ((self.0 >> 7) & 0x7F) as u8,
            (self.0 >> 14) as u8,
        ]
    }

    /// The three 7-bit wire bytes, most significant first (the order of MIDI
    /// Tuning's frequency data `xx yy zz` and channel mask `ff gg hh`, M1
    /// p.47).
    #[inline]
    #[must_use]
    pub const fn to_be7(self) -> [u8; 3] {
        let [lsb, mid, msb] = self.to_le7();
        [msb, mid, lsb]
    }

    /// The value of three 7-bit wire bytes, least significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_le7(bytes: [u8; 3]) -> Option<Self> {
        if (bytes[0] | bytes[1] | bytes[2]) & 0x80 != 0 {
            return None;
        }
        Some(Self(
            (bytes[0] as u32) | (bytes[1] as u32) << 7 | (bytes[2] as u32) << 14,
        ))
    }

    /// The value of three 7-bit wire bytes, most significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_be7(bytes: [u8; 3]) -> Option<Self> {
        Self::from_le7([bytes[2], bytes[1], bytes[0]])
    }
}

impl U28 {
    /// The four 7-bit wire bytes, least significant first.
    #[inline]
    #[must_use]
    pub const fn to_le7(self) -> [u8; 4] {
        [
            (self.0 & 0x7F) as u8,
            ((self.0 >> 7) & 0x7F) as u8,
            ((self.0 >> 14) & 0x7F) as u8,
            (self.0 >> 21) as u8,
        ]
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
        if (bytes[0] | bytes[1] | bytes[2] | bytes[3]) & 0x80 != 0 {
            return None;
        }
        Some(Self(
            (bytes[0] as u32)
                | (bytes[1] as u32) << 7
                | (bytes[2] as u32) << 14
                | (bytes[3] as u32) << 21,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{U14, U21, U28};

    #[test]
    fn a_u14_is_two_seven_bit_bytes_least_significant_first() {
        assert_eq!(U14::new(0x2001).unwrap().to_le7(), [0x01, 0x40]);
        assert_eq!(U14::new(0x3FFF).unwrap().to_le7(), [0x7F, 0x7F]);
        assert_eq!(U14::from_le7([0x01, 0x40]), Some(U14::new(0x2001).unwrap()));
        assert_eq!(U14::from_le7([0x80, 0]), None);
        assert_eq!(U14::from_le7([0, 0x80]), None);
    }

    /// M1 p.47, frequency data `0xxxxxxx 0abcdefg 0hijklmn`: three septets, most
    /// significant first, with `43 00 00` (A-440) and `42 7F 7F` (439.9984 Hz) in its examples.
    #[test]
    fn a_u21_is_three_seven_bit_bytes_most_significant_first() {
        assert_eq!(U21::from_be7([0x43, 0, 0]).map(U21::get), Some(0x43 << 14));
        assert_eq!(
            U21::from_be7([0x42, 0x7F, 0x7F]).map(U21::get),
            Some((0x43 << 14) - 1)
        );
        assert_eq!(U21::from_be7([0x7F; 3]), Some(U21::MAX));
        assert_eq!(U21::MAX.get(), 0x1F_FFFF);
        assert_eq!(U21::new(0x43 << 14 | 1).unwrap().to_be7(), [0x43, 0, 1]);
    }

    /// M1 p.36, Dump Header `ff ff ff`: the sample period in nanoseconds, "LSB first".
    /// A 44.1 kHz sample is 22 675 ns, `13 31 01`.
    #[test]
    fn a_u21_is_three_seven_bit_bytes_least_significant_first() {
        assert_eq!(U21::new(22_675).unwrap().to_le7(), [0x13, 0x31, 0x01]);
        assert_eq!(U21::from_le7([0x13, 0x31, 0x01]), U21::new(22_675));
        assert_eq!(U21::from_le7([0x7F; 3]), Some(U21::MAX));
        assert_eq!(U21::new(1 << 14).unwrap().to_le7(), [0, 0, 1]);
        for at in 0..3 {
            let mut bytes = [0u8; 3];
            bytes[at] = 0x80;
            assert_eq!(U21::from_le7(bytes), None);
            assert_eq!(U21::from_be7(bytes), None);
        }
        assert_eq!(U21::new(0x20_0000), None);
    }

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
    fn a_length_is_refused_above_the_width() {
        assert_eq!(U14::from_len(0x3FFF), Some(U14::MAX));
        assert_eq!(U14::from_len(0x4000), None);
        assert_eq!(U28::from_len(0x0FFF_FFFF), Some(U28::MAX));
        assert_eq!(U28::from_len(0x1000_0000), None);
    }
}
