//! [`DataBytes`]: a number carried in several 7-bit data bytes.

use crate::U7;

/// A number stored in one to five data bytes, each holding 7 bits.
///
/// System Exclusive messages store numbers this way, because a data byte's top bit is always 0
/// (MIDI 1.0 Data Bytes: "the Most Significant Bit (MSB) is always set to binary 0"). The width is
/// part of the value, so a number too big for its width is refused, never cut off.
///
/// In method names, `le_bytes` means least significant byte first, and `be_bytes` most significant
/// first. Sample Dump numbers are least significant first. A sample word sits left-justified, most
/// significant byte first ([`from_word`](Self::from_word)), as does a MIDI Tuning fraction.
///
/// # Examples
///
/// `0x1234` in three bytes:
///
/// ```
/// use tutti_midi1::{U7, data_types::DataBytes};
///
/// let number = DataBytes::new(0x1234, 3).unwrap();
/// assert_eq!((number.get(), number.width()), (0x1234, 3));
/// let bytes: Vec<u8> = number.to_le_bytes().map(U7::get).collect();
/// assert_eq!(bytes, [0x34, 0x24, 0x00]);
/// assert_eq!(DataBytes::new(0x4000, 2), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataBytes {
    value: u64,
    width: u8,
}

impl DataBytes {
    /// The most data bytes a value takes.
    pub const MAX_WIDTH: u8 = 5;

    /// Creates `value` in `width` data bytes.
    ///
    /// Returns `None` for a width of 0 or past [`MAX_WIDTH`](Self::MAX_WIDTH), or a value with a
    /// bit past `7 * width`.
    ///
    /// # Examples
    ///
    /// See [`DataBytes`](DataBytes#examples) for an example.
    #[must_use]
    pub const fn new(value: u64, width: u8) -> Option<Self> {
        if width == 0 || width > Self::MAX_WIDTH || value >> (7 * width as u32) != 0 {
            None
        } else {
            Some(Self { value, width })
        }
    }

    /// Returns the number.
    ///
    /// See [`DataBytes`](DataBytes#examples) for an example.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.value
    }

    /// Returns how many data bytes carry it.
    ///
    /// See [`DataBytes`](DataBytes#examples) for an example.
    #[must_use]
    pub const fn width(self) -> u8 {
        self.width
    }

    /// Creates `value` in `width` data bytes, dropping the bits past `7 * width`.
    ///
    /// Returns `None` for a width of 0 or past [`MAX_WIDTH`](Self::MAX_WIDTH).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::DataBytes;
    ///
    /// assert_eq!(DataBytes::masked(0x4001, 2), DataBytes::new(1, 2));
    /// assert_eq!(DataBytes::masked(1, 0), None);
    /// ```
    #[must_use]
    pub const fn masked(value: u64, width: u8) -> Option<Self> {
        if width == 0 || width > Self::MAX_WIDTH {
            return None;
        }
        Self::new(value & (u64::MAX >> (64 - 7 * width as u32)), width)
    }

    /// Returns the number in `N` data bytes, least significant first.
    ///
    /// Returns `None` if a byte has its top bit set, or `N` is 0 or past
    /// [`MAX_WIDTH`](Self::MAX_WIDTH).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::DataBytes;
    ///
    /// assert_eq!(DataBytes::from_le_byte_array([0x34, 0x24, 0x00]), DataBytes::new(0x1234, 3));
    /// assert_eq!(DataBytes::from_le_byte_array([0x34, 0x80]), None);
    /// ```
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

    /// Returns the low `N` data bytes of `value`, least significant first, dropping the rest.
    ///
    /// Use it for a value whose type already fits in `N` bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::DataBytes;
    ///
    /// assert_eq!(DataBytes::to_le_bytes_masked::<2>(0x1234), [0x34, 0x24]);
    /// ```
    #[must_use]
    pub const fn to_le_bytes_masked<const N: usize>(value: u64) -> [u8; N] {
        let mut bytes = [0u8; N];
        let mut place = 0;
        while place < N {
            bytes[place] = (value >> (7 * place) & 0x7F) as u8;
            place += 1;
        }
        bytes
    }

    /// Returns the number of the data bytes, least significant first.
    ///
    /// Returns `None` for no bytes or more than [`MAX_WIDTH`](Self::MAX_WIDTH).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, data_types::DataBytes};
    ///
    /// let [low, high] = U7::array([0x34, 0x24]).unwrap();
    /// assert_eq!(DataBytes::from_le_bytes(&[low, high]).unwrap().get(), 0x1234);
    /// assert_eq!(DataBytes::from_be_bytes(&[high, low]).unwrap().get(), 0x1234);
    /// ```
    #[must_use]
    pub fn from_le_bytes(bytes: &[U7]) -> Option<Self> {
        let width = u8::try_from(bytes.len()).ok()?;
        let value = bytes
            .iter()
            .rev()
            .fold(0u64, |value, byte| value << 7 | u64::from(byte.get()));
        Self::new(value, width)
    }

    /// Returns the number of the data bytes, most significant first.
    ///
    /// Returns `None` for no bytes or more than [`MAX_WIDTH`](Self::MAX_WIDTH). See
    /// [`from_le_bytes`](Self::from_le_bytes) for an example.
    #[must_use]
    pub fn from_be_bytes(bytes: &[U7]) -> Option<Self> {
        let width = u8::try_from(bytes.len()).ok()?;
        let value = bytes
            .iter()
            .fold(0u64, |value, byte| value << 7 | u64::from(byte.get()));
        Self::new(value, width)
    }

    /// Returns the data bytes, least significant first; reverse them for most significant first.
    ///
    /// # Examples
    ///
    /// See [`DataBytes`](DataBytes#examples) for an example.
    pub fn to_le_bytes(self) -> impl ExactSizeIterator<Item = U7> + DoubleEndedIterator + Clone {
        (0..self.width).map(move |place| {
            U7::masked(u8::try_from(self.value >> (7 * u32::from(place)) & 0x7F).unwrap_or(0))
        })
    }

    /// Returns the data bytes that carry a `bits`-bit sample, as the Sample Dump Standard does.
    ///
    /// The sample's top bit goes at the top of the first byte, and unused low bits are 0 (MIDI 1.0
    /// Sample Dump Standard, Data Packet). Returns `None` if the sample has more than `bits` bits,
    /// or does not fit in `width` data bytes.
    ///
    /// # Examples
    ///
    /// A 16-bit sample in three data bytes, then back:
    ///
    /// ```
    /// use tutti_midi1::{U7, data_types::DataBytes};
    ///
    /// let number = DataBytes::from_word(0x8001, 16, 3).unwrap();
    /// let bytes: Vec<u8> = number.to_le_bytes().rev().map(U7::get).collect();
    /// assert_eq!(bytes, [0x40, 0x00, 0x20]);
    /// assert_eq!(number.to_word(16), 0x8001);
    /// assert_eq!(DataBytes::from_word(0x1_0000, 16, 3), None);
    /// ```
    #[must_use]
    pub fn from_word(word: u32, bits: u8, width: u8) -> Option<Self> {
        let padding = (7 * u32::from(width)).checked_sub(u32::from(bits))?;
        if bits > 32 || u64::from(word) >> bits != 0 {
            return None;
        }
        Self::new(u64::from(word) << padding, width)
    }

    /// Returns the sample of `bits` bits that these data bytes carry: the reverse of
    /// [`from_word`](Self::from_word).
    ///
    /// See [`from_word`](Self::from_word) for an example.
    #[must_use]
    pub fn to_word(self, bits: u8) -> u32 {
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

    /// A 16-bit word 0x8001 in three data bytes is left-justified with five zero bits below it.
    /// Spec: m1/sample-dump/data-packet#1
    #[test]
    fn a_sixteen_bit_word_is_left_justified_in_three_data_bytes() {
        let number = DataBytes::from_word(0x8001, 16, 3).unwrap();
        let bytes: Vec<U7> = number.to_le_bytes().rev().collect();
        assert_eq!(bytes, seven(&[0x40, 0x00, 0x20]));
        assert_eq!(
            DataBytes::from_be_bytes(&bytes).unwrap().to_word(16),
            0x8001
        );
        assert_eq!(
            DataBytes::from_word(0x1_0000, 16, 3),
            None,
            "a bit above the word is refused"
        );
    }

    /// DataBytes are least significant first: 0x1234 over three bytes is 34 24 00.
    #[test]
    fn data_bytes_run_least_significant_first() {
        let number = DataBytes::new(0x1234, 3).unwrap();
        let bytes: Vec<U7> = number.to_le_bytes().collect();
        assert_eq!(bytes, seven(&[0x34, 0x24, 0x00]));
        assert_eq!(DataBytes::from_le_bytes(&bytes), Some(number));
        assert_eq!(
            DataBytes::to_le_bytes_masked::<3>(0x1234),
            [0x34, 0x24, 0x00]
        );
        assert_eq!(DataBytes::to_le_bytes_masked::<2>(0x1234), [0x34, 0x24]);
        assert_eq!(
            DataBytes::from_le_byte_array([0x34, 0x24, 0x00]),
            Some(number)
        );
        assert_eq!(DataBytes::from_le_byte_array([0x34, 0x80]), None);
    }

    /// A number fits the width it names and no narrower one: 14 bits in two data bytes, 35 in five.
    #[test]
    fn a_value_past_its_width_is_refused() {
        assert!(DataBytes::new(0x3FFF, 2).is_some());
        assert_eq!(DataBytes::new(0x4000, 2), None);
        assert!(DataBytes::new((1 << 35) - 1, 5).is_some());
        assert_eq!(DataBytes::new(1 << 35, 5), None);
        assert_eq!(DataBytes::new(0, 0), None);
        assert_eq!(DataBytes::new(0, 6), None);
        assert_eq!(DataBytes::masked(0x4001, 2), DataBytes::new(1, 2));
        assert_eq!(DataBytes::masked(1, 0), None);
    }
}
