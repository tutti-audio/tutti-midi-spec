//! [`Septets`]: a number carried in a run of 7-bit data bytes.

use crate::U7;

/// An unsigned number stored in one to five 7-bit bytes ("septets"), as System Exclusive messages
/// store numbers because each data byte has only 7 usable bits.
///
/// The width is part of the value, so a number that does not fit its width is refused, never
/// truncated. In method names, `le_bytes` means 7-bit data bytes, least significant first, and
/// `be_bytes` means 7-bit data bytes, most significant first.
///
/// The bytes are least significant first ([`to_le_bytes`](Self::to_le_bytes), the order of the
/// MIDI Tuning and Sample Dump numbers); a sample word rides left-justified, most significant
/// byte first ([`from_word`](Self::from_word)).
///
/// ```
/// use tutti_midi1::{Septets, U7};
///
/// let septets = Septets::new(0x1234, 3).unwrap();
/// let bytes: Vec<u8> = septets.to_le_bytes().map(U7::get).collect();
/// assert_eq!(bytes, [0x34, 0x24, 0x00]);
/// assert_eq!(Septets::new(0x4000, 2), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Septets {
    value: u64,
    width: u8,
}

impl Septets {
    /// The most septets a value takes.
    pub const MAX_WIDTH: u8 = 5;

    /// `value` in `width` septets; `None` for a width of 0 or past
    /// [`MAX_WIDTH`](Self::MAX_WIDTH) and for a value that has a bit past `7 * width`.
    #[must_use]
    pub const fn new(value: u64, width: u8) -> Option<Self> {
        if width == 0 || width > Self::MAX_WIDTH || value >> (7 * width as u32) != 0 {
            None
        } else {
            Some(Self { value, width })
        }
    }

    /// The number.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.value
    }

    /// How many septets carry it.
    #[must_use]
    pub const fn width(self) -> u8 {
        self.width
    }

    /// `value` in `width` septets with the bits past `7 * width` dropped; `None` for a width of 0
    /// or past [`MAX_WIDTH`](Self::MAX_WIDTH).
    #[must_use]
    pub const fn masked(value: u64, width: u8) -> Option<Self> {
        if width == 0 || width > Self::MAX_WIDTH {
            return None;
        }
        Self::new(value & (u64::MAX >> (64 - 7 * width as u32)), width)
    }

    /// The number of `N` 7-bit data bytes, least significant first; `None` when a byte has its
    /// top bit set or `N` is no width.
    #[must_use]
    pub const fn from_le_byte_array<const N: usize>(bytes: [u8; N]) -> Option<Self> {
        if N == 0 || N > Self::MAX_WIDTH as usize {
            return None;
        }
        let mut value = 0u64;
        let mut place = 0;
        while place < N {
            if bytes[place] & 0x80 != 0 {
                return None;
            }
            value |= (bytes[place] as u64) << (7 * place);
            place += 1;
        }
        Some(Self {
            value,
            width: N as u8,
        })
    }

    /// The low `N` 7-bit data bytes of `value`, least significant first, the bits past `7 * N`
    /// dropped: for a value a type of that width already holds.
    #[must_use]
    pub const fn from_le_bytes_masked<const N: usize>(value: u64) -> [u8; N] {
        let mut bytes = [0u8; N];
        let mut place = 0;
        while place < N {
            bytes[place] = (value >> (7 * place) & 0x7F) as u8;
            place += 1;
        }
        bytes
    }

    /// The number of the 7-bit data `bytes`, least significant first; `None` for no byte or more
    /// than [`MAX_WIDTH`](Self::MAX_WIDTH).
    #[must_use]
    pub fn from_le_bytes(bytes: &[U7]) -> Option<Self> {
        let width = u8::try_from(bytes.len()).ok()?;
        let value = bytes
            .iter()
            .rev()
            .fold(0u64, |value, byte| value << 7 | u64::from(byte.get()));
        Self::new(value, width)
    }

    /// The number of the 7-bit data `bytes`, most significant first; `None` for no byte or more
    /// than [`MAX_WIDTH`](Self::MAX_WIDTH).
    #[must_use]
    pub fn from_be_bytes(bytes: &[U7]) -> Option<Self> {
        let width = u8::try_from(bytes.len()).ok()?;
        let value = bytes
            .iter()
            .fold(0u64, |value, byte| value << 7 | u64::from(byte.get()));
        Self::new(value, width)
    }

    /// The 7-bit data bytes, least significant first; reverse it for most significant first.
    pub fn to_le_bytes(self) -> impl ExactSizeIterator<Item = U7> + DoubleEndedIterator + Clone {
        (0..self.width).map(move |place| {
            U7::masked(u8::try_from(self.value >> (7 * u32::from(place)) & 0x7F).unwrap_or(0))
        })
    }

    /// Returns the septets that carry a `bits`-bit sample, as the Sample Dump Standard does: the
    /// sample's most significant bit goes in the top of the first septet, and unused low bits are
    /// 0 (MIDI 1.0 Sample Dump Standard, Data Packet). Returns `None` if the sample has more than
    /// `bits` bits, or does not fit in `width` septets.
    #[must_use]
    pub fn from_word(word: u32, bits: u8, width: u8) -> Option<Self> {
        let padding = (7 * u32::from(width)).checked_sub(u32::from(bits))?;
        if bits > 32 || u64::from(word) >> bits != 0 {
            return None;
        }
        Self::new(u64::from(word) << padding, width)
    }

    /// The sample word of `bits` significant bits that these septets carry left-justified: the
    /// inverse of [`from_word`](Self::from_word).
    #[must_use]
    pub fn word(self, bits: u8) -> u32 {
        let padding = (7 * u32::from(self.width)).saturating_sub(u32::from(bits));
        u32::try_from(self.value >> padding).unwrap_or(u32::MAX)
    }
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
        let septets = Septets::from_word(0x8001, 16, 3).unwrap();
        let bytes: Vec<U7> = septets.to_le_bytes().rev().collect();
        assert_eq!(bytes, seven(&[0x40, 0x00, 0x20]));
        assert_eq!(Septets::from_be_bytes(&bytes).unwrap().word(16), 0x8001);
        assert_eq!(
            Septets::from_word(0x1_0000, 16, 3),
            None,
            "a bit above the word is refused"
        );
    }

    /// Septets are least significant first: 0x1234 over three bytes is 34 24 00.
    /// Spec: m1/tuning/frequency#1
    #[test]
    fn septets_run_least_significant_first() {
        let septets = Septets::new(0x1234, 3).unwrap();
        let bytes: Vec<U7> = septets.to_le_bytes().collect();
        assert_eq!(bytes, seven(&[0x34, 0x24, 0x00]));
        assert_eq!(Septets::from_le_bytes(&bytes), Some(septets));
        assert_eq!(
            Septets::from_le_bytes_masked::<3>(0x1234),
            [0x34, 0x24, 0x00]
        );
        assert_eq!(Septets::from_le_bytes_masked::<2>(0x1234), [0x34, 0x24]);
        assert_eq!(
            Septets::from_le_byte_array([0x34, 0x24, 0x00]),
            Some(septets)
        );
        assert_eq!(Septets::from_le_byte_array([0x34, 0x80]), None);
    }

    /// A number fits the width it names and no narrower one: 14 bits in two septets, 35 in five.
    #[test]
    fn a_value_past_its_width_is_refused() {
        assert!(Septets::new(0x3FFF, 2).is_some());
        assert_eq!(Septets::new(0x4000, 2), None);
        assert!(Septets::new((1 << 35) - 1, 5).is_some());
        assert_eq!(Septets::new(1 << 35, 5), None);
        assert_eq!(Septets::new(0, 0), None);
        assert_eq!(Septets::new(0, 6), None);
        assert_eq!(Septets::masked(0x4001, 2), Septets::new(1, 2));
        assert_eq!(Septets::masked(1, 0), None);
    }
}
