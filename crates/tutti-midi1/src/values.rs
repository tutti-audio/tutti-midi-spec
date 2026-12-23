//! The wire-width integers MIDI 1.0 carries (MIDI 1.0 Detailed Specification, Data Bytes): a 4-bit
//! nibble, a 7-bit data byte, the 14-bit value of two data bytes, the 21-bit value of three and the
//! 28-bit value of four, each a value of a stated range, so a field cannot hold one the wire
//! cannot carry.
//!
//! The public constructor refuses a value out of range, and no constructor stores one.

use tutti_units::{Normalized, RoundFrom, Unit, Velocity};

use crate::data_types::DataBytes;

/// A 4-bit unsigned integer, from 0 to 15: the nibble of MIDI Time Code (RP-004/008, "a nibble
/// (four bits)").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 4))]
pub struct U4(u8);

impl U4 {
    /// The two nibbles of `byte`, low first: how a character rides in the MIDI Time Code user
    /// bits and cueing information (M1, MIDI Time Code).
    #[must_use]
    pub const fn split_byte(byte: u8) -> [Self; 2] {
        [Self::masked(byte), Self::masked(byte >> 4)]
    }

    /// The byte of two nibbles, `low` then `high`: the inverse of [`split_byte`](Self::split_byte).
    #[must_use]
    pub const fn join_byte(low: Self, high: Self) -> u8 {
        low.get() | high.get() << 4
    }
}

/// A 7-bit unsigned integer, from 0 to 127: the size of one MIDI data byte (MIDI 1.0 Detailed
/// Specification, Data Bytes: the Most Significant Bit is always 0).
///
/// Velocities, pressures, program numbers and controller values are `U7`s. A byte with the top
/// bit set is a status byte, not data, so [`U7::new`] returns `None` for 128 and up.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
///
/// assert_eq!(U7::new(127).map(U7::get), Some(127));
/// assert_eq!(U7::new(128), None);
/// ```
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, bytemuck::NoUninit, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 7))]
pub struct U7(u8);

impl From<U4> for U7 {
    /// A nibble as the data byte that carries it, its high bits zero.
    fn from(nibble: U4) -> Self {
        Self(nibble.0)
    }
}

/// A 14-bit unsigned integer, from 0 to 16383, carried in two data bytes, the LSB then the MSB: a
/// Pitch Bend Change or a Song Position Pointer (MIDI 1.0 Detailed Specification, Table II, Table V).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 14))]
pub struct U14(u16);

/// A 28-bit unsigned integer, carried in four data bytes. MIDI-CI uses one to identify a device (its MUID).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 28))]
pub struct U28(u32);

impl U28 {
    /// The four 7-bit data bytes, least significant first.
    #[inline]
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 4] {
        DataBytes::to_le_bytes_masked(self.0 as u64)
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

    /// The value of four 7-bit data bytes, least significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_le_bytes(bytes: [u8; 4]) -> Option<Self> {
        match DataBytes::from_le_byte_array(bytes) {
            Some(septets) => Self::new(septets.get() as u32),
            None => None,
        }
    }
}

/// A 21-bit value (`0..=0x1F_FFFF`): three 7-bit data bytes, as a MIDI Tuning
/// frequency, a Sample Dump period, length or loop point, or a channel mask
/// carries one (M1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 21))]
pub struct U21(u32);

impl U14 {
    /// The middle of the 14-bit range, `0x2000`: a pitch bend wheel at rest.
    pub const CENTER: Self = Self::new(0x2000).unwrap();

    /// The value whose upper seven bits are `msb` and lower seven `lsb`: the
    /// inverse of [`msb`](Self::msb) and [`lsb`](Self::lsb).
    #[inline]
    #[must_use]
    pub const fn from_msb_lsb(msb: U7, lsb: U7) -> Self {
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

    /// The two 7-bit data bytes, least significant first (the MIDI-CI and
    /// MIDI Tuning order).
    #[inline]
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 2] {
        DataBytes::to_le_bytes_masked(self.0 as u64)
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

    /// The value of two 7-bit data bytes, least significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_le_bytes(bytes: [u8; 2]) -> Option<Self> {
        match DataBytes::from_le_byte_array(bytes) {
            Some(septets) => Self::new(septets.get() as u16),
            None => None,
        }
    }
}

impl U21 {
    /// The three 7-bit data bytes, least significant first (the order of the
    /// Sample Dump Standard's `ff ff ff`, "LSB first", M1 p.36).
    #[inline]
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 3] {
        DataBytes::to_le_bytes_masked(self.0 as u64)
    }

    /// The three 7-bit data bytes, most significant first (the order of MIDI
    /// Tuning's frequency data `xx yy zz` and channel mask `ff gg hh`, M1
    /// p.47).
    #[inline]
    #[must_use]
    pub const fn to_be_bytes(self) -> [u8; 3] {
        let [lsb, mid, msb] = self.to_le_bytes();
        [msb, mid, lsb]
    }

    /// The value of three 7-bit data bytes, least significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_le_bytes(bytes: [u8; 3]) -> Option<Self> {
        match DataBytes::from_le_byte_array(bytes) {
            Some(septets) => Self::new(septets.get() as u32),
            None => None,
        }
    }

    /// The value of three 7-bit data bytes, most significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_be_bytes(bytes: [u8; 3]) -> Option<Self> {
        Self::from_le_bytes([bytes[2], bytes[1], bytes[0]])
    }
}

impl U7 {
    /// A switch controller's position: ON from 64, OFF below (MIDI 1.0 Detailed Specification,
    /// Control Change: "recognize 0-63 as OFF and 64-127 as ON").
    #[inline]
    #[must_use]
    pub const fn is_on(self) -> bool {
        self.0 >= 64
    }

    /// The data bytes of `bytes`, or `None` when one has its top bit set: where a fixed field of
    /// bytes from outside becomes data.
    ///
    /// ```
    /// use tutti_midi1::U7;
    ///
    /// assert_eq!(U7::array([1, 0x7F]).map(|data| data.map(U7::get)), Some([1, 0x7F]));
    /// assert_eq!(U7::array([1, 0x80]), None);
    /// ```
    #[must_use]
    pub const fn array<const N: usize>(bytes: [u8; N]) -> Option<[Self; N]> {
        let mut data = [Self::MIN; N];
        let mut at = 0;
        while at < N {
            match Self::new(bytes[at]) {
                Some(byte) => data[at] = byte,
                None => return None,
            }
            at += 1;
        }
        Some(data)
    }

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

/// The 7-bit data byte as a position on `0..=1`: `get() / 127`, rounded to the nearest `f64`.
///
/// The ends are exact, `0` is `0.0` and `127` is `1.0`. Every wire value comes back unchanged
/// through the conversion the other way.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_units::{Normalized, RoundFrom};
///
/// assert_eq!(Normalized::round_from(U7::MIN).get(), 0.0);
/// assert_eq!(Normalized::round_from(U7::MAX).get(), 1.0);
/// assert_eq!(Normalized::round_from(U7::new(64).unwrap()).get(), 64.0 / 127.0);
/// ```
impl RoundFrom<U7> for Normalized {
    #[inline]
    fn round_from(value: U7) -> Self {
        Normalized::clamped(f64::from(value.get()) / 127.0)
    }
}

/// A position on `0..=1` as 7-bit data byte `round(n * 127)`, the nearest value, a half rounding away
/// from zero. The result is at most half a step, `0.5 / 127` of the interval, from the exact
/// position, and every wire value is the result for its own position.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_units::{Normalized, RoundFrom};
///
/// assert_eq!(U7::round_from(Normalized::new(0.0).unwrap()), U7::MIN);
/// assert_eq!(U7::round_from(Normalized::new(1.0).unwrap()), U7::MAX);
/// ```
impl RoundFrom<Normalized> for U7 {
    #[inline]
    fn round_from(value: Normalized) -> Self {
        // On `0..=1`, so the rounded product is on `0..=127` and fits the type.
        Self::masked(libm::round(value.get() * 127.0) as u8)
    }
}

/// The 7-bit velocity on `0..=1`: `get() / 127`, as for a [`Normalized`].
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_units::{RoundFrom, Velocity};
///
/// assert_eq!(Velocity::round_from(U7::new(64).unwrap()).get(), 64.0 / 127.0);
/// ```
impl RoundFrom<U7> for Velocity {
    #[inline]
    fn round_from(value: U7) -> Self {
        Velocity::clamped(f64::from(value.get()) / 127.0)
    }
}

/// A velocity as 7-bit data byte `round(v * 127)`, as for a [`Normalized`]. A velocity below
/// `0.5 / 127` is byte 0, which in a Note On means Note Off (MIDI 1.0 Detailed Specification, Note On).
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_units::{RoundFrom, Velocity};
///
/// assert_eq!(U7::round_from(Velocity::MAX), U7::MAX);
/// assert_eq!(U7::round_from(Velocity::SILENT), U7::MIN);
/// ```
impl RoundFrom<Velocity> for U7 {
    #[inline]
    fn round_from(value: Velocity) -> Self {
        // On `0..=1`, so the rounded product is on `0..=127` and fits the type.
        Self::masked(libm::round(value.get() * 127.0) as u8)
    }
}

/// The 14-bit value as a position on `0..=1`: `get() / 16383`, rounded to the nearest `f64`.
///
/// The ends are exact, `0` is `0.0` and `16383` is `1.0`. Every wire value comes back unchanged
/// through the conversion the other way.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U14;
/// use tutti_units::{Normalized, RoundFrom};
///
/// assert_eq!(Normalized::round_from(U14::MIN).get(), 0.0);
/// assert_eq!(Normalized::round_from(U14::MAX).get(), 1.0);
/// assert_eq!(Normalized::round_from(U14::new(8192).unwrap()).get(), 8192.0 / 16383.0);
/// ```
impl RoundFrom<U14> for Normalized {
    #[inline]
    fn round_from(value: U14) -> Self {
        Normalized::clamped(f64::from(value.get()) / 16383.0)
    }
}

/// A position on `0..=1` as 14-bit value `round(n * 16383)`, the nearest value, a half rounding away
/// from zero. The result is at most half a step, `0.5 / 16383` of the interval, from the exact
/// position, and every wire value is the result for its own position.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U14;
/// use tutti_units::{Normalized, RoundFrom};
///
/// assert_eq!(U14::round_from(Normalized::new(0.0).unwrap()), U14::MIN);
/// assert_eq!(U14::round_from(Normalized::new(1.0).unwrap()), U14::MAX);
/// ```
impl RoundFrom<Normalized> for U14 {
    #[inline]
    fn round_from(value: Normalized) -> Self {
        // On `0..=1`, so the rounded product is on `0..=16383` and fits the type.
        Self::masked(libm::round(value.get() * 16383.0) as u16)
    }
}

// The wire reads: a value from the front of a byte slice, with the bytes after it, in the shape
// of `slice::split_first_chunk`. `None` when the slice is too short or a byte of the value has
// its top bit set; a caller that must tell the two apart checks the length.

impl U7 {
    /// The data byte that opens `input`, and the bytes after it; `None` when `input` is empty or
    /// that byte has its top bit set.
    ///
    /// ```
    /// use tutti_midi1::U7;
    ///
    /// let (first, rest) = U7::split_first(&[0x40, 0xF7]).unwrap();
    /// assert_eq!((first.get(), rest), (0x40, &[0xF7][..]));
    /// assert_eq!(U7::split_first(&[0x80]), None);
    /// ```
    #[must_use]
    pub const fn split_first(input: &[u8]) -> Option<(Self, &[u8])> {
        match input.split_first() {
            Some((&byte, rest)) => match Self::new(byte) {
                Some(data) => Some((data, rest)),
                None => None,
            },
            None => None,
        }
    }

    /// The `N` data bytes that open `input`, and the bytes after them; `None` when `input` holds
    /// fewer than `N` or one of them has its top bit set.
    #[must_use]
    pub const fn split_first_chunk<const N: usize>(input: &[u8]) -> Option<([Self; N], &[u8])> {
        match input.split_first_chunk() {
            Some((&bytes, rest)) => match Self::array(bytes) {
                Some(data) => Some((data, rest)),
                None => None,
            },
            None => None,
        }
    }
}

impl U14 {
    /// The value of the two data bytes that open `input`, least significant first (a pitch bend,
    /// a MIDI-CI field), and the bytes after them.
    #[must_use]
    pub const fn split_first_le_bytes(input: &[u8]) -> Option<(Self, &[u8])> {
        match input.split_first_chunk() {
            Some((&bytes, rest)) => match Self::from_le_bytes(bytes) {
                Some(value) => Some((value, rest)),
                None => None,
            },
            None => None,
        }
    }

    /// The value of the two data bytes that open `input`, most significant first (a MIDI Tuning
    /// fraction, a Global Parameter Control slot), and the bytes after them.
    #[must_use]
    pub const fn split_first_be_bytes(input: &[u8]) -> Option<(Self, &[u8])> {
        match input.split_first_chunk() {
            Some((&[msb, lsb], rest)) => match Self::from_le_bytes([lsb, msb]) {
                Some(value) => Some((value, rest)),
                None => None,
            },
            None => None,
        }
    }
}

impl U21 {
    /// The value of the three data bytes that open `input`, least significant first (a Sample
    /// Dump number), and the bytes after them.
    #[must_use]
    pub const fn split_first_le_bytes(input: &[u8]) -> Option<(Self, &[u8])> {
        match input.split_first_chunk() {
            Some((&bytes, rest)) => match Self::from_le_bytes(bytes) {
                Some(value) => Some((value, rest)),
                None => None,
            },
            None => None,
        }
    }

    /// The value of the three data bytes that open `input`, most significant first (a MIDI Tuning
    /// channel mask), and the bytes after them.
    #[must_use]
    pub const fn split_first_be_bytes(input: &[u8]) -> Option<(Self, &[u8])> {
        match input.split_first_chunk() {
            Some((&bytes, rest)) => match Self::from_be_bytes(bytes) {
                Some(value) => Some((value, rest)),
                None => None,
            },
            None => None,
        }
    }
}

impl U28 {
    /// The value of the four data bytes that open `input`, least significant first (a MUID), and
    /// the bytes after them.
    #[must_use]
    pub const fn split_first_le_bytes(input: &[u8]) -> Option<(Self, &[u8])> {
        match input.split_first_chunk() {
            Some((&bytes, rest)) => match Self::from_le_bytes(bytes) {
                Some(value) => Some((value, rest)),
                None => None,
            },
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{U4, U7, U14, U21, U28};

    /// M1 p.6: a data byte's most significant bit is 0, so it carries seven bits and no byte
    /// with the top bit set is one.
    ///
    /// Spec: m1/data-byte#1, m1/data-byte#2
    #[test]
    fn a_data_byte_is_the_seven_bits_below_a_clear_top_bit() {
        for byte in 0..=u8::MAX {
            assert_eq!(
                U7::new(byte).map(U7::get),
                (byte & 0x80 == 0).then_some(byte)
            );
        }
    }

    #[test]
    fn a_u14_is_two_seven_bit_bytes_least_significant_first() {
        assert_eq!(U14::new(0x2001).unwrap().to_le_bytes(), [0x01, 0x40]);
        assert_eq!(U14::new(0x3FFF).unwrap().to_le_bytes(), [0x7F, 0x7F]);
        assert_eq!(
            U14::from_le_bytes([0x01, 0x40]),
            Some(U14::new(0x2001).unwrap())
        );
        assert_eq!(U14::from_le_bytes([0x80, 0]), None);
        assert_eq!(U14::from_le_bytes([0, 0x80]), None);
    }

    /// M1 p.47, frequency data `0xxxxxxx 0abcdefg 0hijklmn`: three septets, most
    /// significant first, with `43 00 00` (A-440) and `42 7F 7F` (439.9984 Hz) in its examples.
    #[test]
    fn a_u21_is_three_seven_bit_bytes_most_significant_first() {
        assert_eq!(
            U21::from_be_bytes([0x43, 0, 0]).map(U21::get),
            Some(0x43 << 14)
        );
        assert_eq!(
            U21::from_be_bytes([0x42, 0x7F, 0x7F]).map(U21::get),
            Some((0x43 << 14) - 1)
        );
        assert_eq!(U21::from_be_bytes([0x7F; 3]), Some(U21::MAX));
        assert_eq!(U21::MAX.get(), 0x1F_FFFF);
        assert_eq!(
            U21::new(0x43 << 14 | 1).unwrap().to_be_bytes(),
            [0x43, 0, 1]
        );
    }

    /// M1 p.36, Dump Header `ff ff ff`: the sample period in nanoseconds, "LSB first".
    /// A 44.1 kHz sample is 22 675 ns, `13 31 01`.
    #[test]
    fn a_u21_is_three_seven_bit_bytes_least_significant_first() {
        assert_eq!(U21::new(22_675).unwrap().to_le_bytes(), [0x13, 0x31, 0x01]);
        assert_eq!(U21::from_le_bytes([0x13, 0x31, 0x01]), U21::new(22_675));
        assert_eq!(U21::from_le_bytes([0x7F; 3]), Some(U21::MAX));
        assert_eq!(U21::new(1 << 14).unwrap().to_le_bytes(), [0, 0, 1]);
        for at in 0..3 {
            let mut bytes = [0u8; 3];
            bytes[at] = 0x80;
            assert_eq!(U21::from_le_bytes(bytes), None);
            assert_eq!(U21::from_be_bytes(bytes), None);
        }
        assert_eq!(U21::new(0x20_0000), None);
    }

    #[test]
    fn a_length_is_refused_above_the_14_bit_width() {
        assert_eq!(U14::from_len(0x3FFF), Some(U14::MAX));
        assert_eq!(U14::from_len(0x4000), None);
    }

    /// A data byte's top bit is the sign of a File Dump byte.
    /// Spec: m1/file-dump#1
    #[test]
    fn the_top_bit_of_a_data_byte_is_the_sign() {
        assert_eq!(U7::new(0x41).unwrap().with_top_bit(true), 0xC1);
        assert!(U7::has_top_bit(0xC1) && !U7::has_top_bit(0x41));
    }

    /// A nibble pair is low first.
    #[test]
    fn nibbles_are_low_first() {
        let [low, high] = U4::split_byte(0xA5);
        assert_eq!((low.get(), high.get()), (5, 0xA));
        assert_eq!(U4::join_byte(low, high), 0xA5);
    }

    #[test]
    fn a_u28_is_four_seven_bit_bytes_least_significant_first() {
        assert_eq!(U28::new(0x0FFF_FFFF).unwrap().to_le_bytes(), [0x7F; 4]);
        assert_eq!(U28::new(1 << 21).unwrap().to_le_bytes(), [0, 0, 0, 1]);
        assert_eq!(
            U28::from_le_bytes([1, 2, 3, 4]),
            Some(U28::new(1 | 2 << 7 | 3 << 14 | 4 << 21).unwrap())
        );
        assert_eq!(U28::new(0x1000_0000), None);
        for at in 0..4 {
            let mut bytes = [0u8; 4];
            bytes[at] = 0x80;
            assert_eq!(U28::from_le_bytes(bytes), None);
        }
    }

    #[test]
    fn a_length_is_refused_above_the_28_bit_width() {
        assert_eq!(U28::from_len(0x0FFF_FFFF), Some(U28::MAX));
        assert_eq!(U28::from_len(0x1000_0000), None);
    }

    /// Each wire read takes its own width from the front and leaves the bytes after it.
    #[test]
    fn a_data_byte_is_read_from_the_front_of_a_slice() {
        let (byte, rest) = U7::split_first(&[0x41, 0x80]).unwrap();
        assert_eq!((byte.get(), rest), (0x41, &[0x80][..]));
        assert_eq!(U7::split_first(&[]), None);
        assert_eq!(U7::split_first(&[0x80, 0x00]), None);

        let (chunk, rest) = U7::split_first_chunk::<3>(&[1, 2, 3, 4]).unwrap();
        assert_eq!((chunk.map(U7::get), rest), ([1, 2, 3], &[4][..]));
        assert_eq!(U7::split_first_chunk::<3>(&[1, 2]), None);
        assert_eq!(U7::split_first_chunk::<2>(&[1, 0x80]), None);
    }

    /// 0x1234 is 34 24 least significant first and 24 34 most significant first.
    #[test]
    fn a_fourteen_bit_value_is_read_in_either_order() {
        let (le, rest) = U14::split_first_le_bytes(&[0x34, 0x24, 7]).unwrap();
        assert_eq!((le.get(), rest), (0x1234, &[7][..]));
        let (be, rest) = U14::split_first_be_bytes(&[0x24, 0x34, 7]).unwrap();
        assert_eq!((be.get(), rest), (0x1234, &[7][..]));
        for bad in [&[0x34][..], &[0x80, 0x00], &[0x00, 0x80]] {
            assert_eq!(U14::split_first_le_bytes(bad), None, "{bad:02x?}");
            assert_eq!(U14::split_first_be_bytes(bad), None, "{bad:02x?}");
        }
    }

    /// 21 bits are three data bytes: 0x12345 is 45 46 04 least significant first.
    #[test]
    fn a_twenty_one_bit_value_is_read_in_either_order() {
        let (le, rest) = U21::split_first_le_bytes(&[0x45, 0x46, 0x04, 7]).unwrap();
        assert_eq!((le.get(), rest), (0x12345, &[7][..]));
        let (be, rest) = U21::split_first_be_bytes(&[0x04, 0x46, 0x45, 7]).unwrap();
        assert_eq!((be.get(), rest), (0x12345, &[7][..]));
        for bad in [&[0x45, 0x46][..], &[0x80, 0, 0], &[0, 0, 0x80]] {
            assert_eq!(U21::split_first_le_bytes(bad), None, "{bad:02x?}");
            assert_eq!(U21::split_first_be_bytes(bad), None, "{bad:02x?}");
        }
    }

    /// 28 bits are four data bytes, least significant first.
    #[test]
    fn a_twenty_eight_bit_value_is_read_least_significant_first() {
        let (value, rest) = U28::split_first_le_bytes(&[0x01, 0x02, 0x03, 0x04, 7]).unwrap();
        assert_eq!(value.get(), 1 | 2 << 7 | 3 << 14 | 4 << 21);
        assert_eq!(rest, [7]);
        assert_eq!(U28::split_first_le_bytes(&[1, 2, 3]), None);
        assert_eq!(U28::split_first_le_bytes(&[1, 2, 3, 0x80]), None);
    }
}
