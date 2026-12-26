//! The small numbers MIDI 1.0 carries: a nibble, a data byte, and the 14-, 21- and 28-bit values
//! (Data Bytes).
//!
//! Each has a range, and no constructor stores a value outside it.

use tutti_units::{Normalized, RoundFrom, Unit, Velocity};

use crate::data_types::DataBytes;

/// A number from 0 to 15: the nibble of MIDI Time Code (RP-004/008, "a nibble (four bits)").
///
/// # Examples
///
/// ```
/// use tutti_midi1::data_types::U4;
///
/// assert_eq!(U4::new(15).map(U4::get), Some(15));
/// assert_eq!(U4::new(16), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 4))]
pub struct U4(u8);

impl U4 {
    /// Returns the two nibbles of `byte`, low one first.
    ///
    /// MIDI Time Code user bits and cueing information carry characters this way (M1, MIDI Time
    /// Code).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::U4;
    ///
    /// let [low, high] = U4::split_byte(0xA5);
    /// assert_eq!((low.get(), high.get()), (5, 0xA));
    /// assert_eq!(U4::join_byte(low, high), 0xA5);
    /// ```
    #[must_use]
    pub const fn split_byte(byte: u8) -> [Self; 2] {
        [Self::masked(byte), Self::masked(byte >> 4)]
    }

    /// Returns the byte of two nibbles, `low` then `high`.
    ///
    /// It reverses [`split_byte`](Self::split_byte), which has the example.
    #[must_use]
    pub const fn join_byte(low: Self, high: Self) -> u8 {
        low.get() | high.get() << 4
    }
}

/// A number from 0 to 127: one MIDI data byte.
///
/// A byte with the top bit set is a status byte, not data (MIDI 1.0 Data Bytes: the top bit is
/// always 0). So velocities, pressures, program numbers and controller values are `U7`s.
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

/// A nibble as the data byte that carries it.
impl From<U4> for U7 {
    /// A nibble as the data byte that carries it, its high bits zero.
    fn from(nibble: U4) -> Self {
        Self(nibble.0)
    }
}

/// A number from 0 to 16383, carried in two data bytes, the low one first.
///
/// Pitch bend and song position are `U14`s (MIDI 1.0 Tables II and V).
///
/// # Examples
///
/// ```
/// use tutti_midi1::U14;
///
/// assert_eq!(U14::CENTER.get(), 8192);
/// assert_eq!(U14::new(16_384), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 14))]
pub struct U14(u16);

/// A 28-bit number in four data bytes. MIDI-CI uses one to identify a device (its MUID).
///
/// # Examples
///
/// ```
/// use tutti_midi1::data_types::U28;
///
/// assert_eq!(U28::new(1).unwrap().to_le_bytes(), [1, 0, 0, 0]);
/// assert_eq!(U28::new(0x1000_0000), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 28))]
pub struct U28(u32);

impl U28 {
    /// Returns the four data bytes, least significant first.
    ///
    /// See [`U28`] for an example.
    #[inline]
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 4] {
        DataBytes::to_le_bytes_masked(self.0 as u64)
    }

    /// Returns a length as a `U28`, or `None` above 28 bits.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::U28;
    ///
    /// assert_eq!(U28::from_len(3).map(U28::get), Some(3));
    /// assert_eq!(U28::from_len(1 << 28), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_len(len: usize) -> Option<Self> {
        if len <= Self::MAX.0 as usize {
            Some(Self(len as u32))
        } else {
            None
        }
    }

    /// Returns the value of four data bytes, least significant first, or `None` if a top bit is
    /// set.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::U28;
    ///
    /// assert_eq!(U28::from_le_bytes([1, 0, 0, 0]), U28::new(1));
    /// assert_eq!(U28::from_le_bytes([0x80, 0, 0, 0]), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_le_bytes(bytes: [u8; 4]) -> Option<Self> {
        match DataBytes::from_le_byte_array(bytes) {
            Some(septets) => Self::new(septets.get() as u32),
            None => None,
        }
    }
}

/// A 21-bit number in three data bytes.
///
/// A MIDI Tuning frequency, a Sample Dump period, length or loop point, and a channel mask are
/// `U21`s (M1).
///
/// # Examples
///
/// ```
/// use tutti_midi1::data_types::U21;
///
/// assert_eq!(U21::MAX.get(), 0x1F_FFFF);
/// assert_eq!(U21::new(0x20_0000), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 21))]
pub struct U21(u32);

impl U14 {
    /// The middle of the range, `0x2000`: a pitch wheel at rest.
    pub const CENTER: Self = Self::new(0x2000).unwrap();

    /// Returns the value with `msb` as its upper seven bits and `lsb` as its lower seven.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, U14};
    ///
    /// let [msb, lsb] = U7::array([0x40, 1]).unwrap();
    /// let value = U14::from_msb_lsb(msb, lsb);
    /// assert_eq!(value.get(), 0x2001);
    /// assert_eq!((value.msb(), value.lsb()), (msb, lsb));
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_msb_lsb(msb: U7, lsb: U7) -> Self {
        Self((msb.get() as u16) << 7 | lsb.get() as u16)
    }

    /// Returns the upper seven bits: the second data byte of a pitch bend or song position.
    ///
    /// See [`U14::from_msb_lsb`](Self::from_msb_lsb) for an example.
    #[inline]
    #[must_use]
    pub const fn msb(self) -> U7 {
        U7::masked((self.0 >> 7) as u8)
    }

    /// Returns the lower seven bits: the first data byte.
    ///
    /// See [`U14::from_msb_lsb`](Self::from_msb_lsb) for an example.
    #[inline]
    #[must_use]
    pub const fn lsb(self) -> U7 {
        U7::masked((self.0 & 0x7F) as u8)
    }

    /// Returns the two data bytes, least significant first (the MIDI-CI and MIDI Tuning order).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U14;
    ///
    /// assert_eq!(U14::new(0x2001).unwrap().to_le_bytes(), [0x01, 0x40]);
    /// assert_eq!(U14::from_le_bytes([0x01, 0x40]), U14::new(0x2001));
    /// assert_eq!(U14::from_le_bytes([0x80, 0]), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 2] {
        DataBytes::to_le_bytes_masked(self.0 as u64)
    }

    /// Returns a length as a `U14`, or `None` above 14 bits.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U14;
    ///
    /// assert_eq!(U14::from_len(0x3FFF), Some(U14::MAX));
    /// assert_eq!(U14::from_len(0x4000), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_len(len: usize) -> Option<Self> {
        if len <= Self::MAX.0 as usize {
            Some(Self(len as u16))
        } else {
            None
        }
    }

    /// Returns the value of two data bytes, least significant first, or `None` if a top bit is set.
    ///
    /// See [`to_le_bytes`](Self::to_le_bytes) for an example.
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
    /// Returns the three data bytes, least significant first (Sample Dump's `ff ff ff`, "LSB
    /// first", M1 p.36).
    ///
    /// # Examples
    ///
    /// A sample period of 22 675 ns:
    ///
    /// ```
    /// use tutti_midi1::data_types::U21;
    ///
    /// let period = U21::new(22_675).unwrap();
    /// assert_eq!(period.to_le_bytes(), [0x13, 0x31, 0x01]);
    /// assert_eq!(period.to_be_bytes(), [0x01, 0x31, 0x13]);
    /// ```
    #[inline]
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 3] {
        DataBytes::to_le_bytes_masked(self.0 as u64)
    }

    /// Returns the three data bytes, most significant first.
    ///
    /// This is the order of MIDI Tuning's frequency data `xx yy zz` and channel mask `ff gg hh` (M1
    /// p.47). See [`to_le_bytes`](Self::to_le_bytes) for an example.
    #[inline]
    #[must_use]
    pub const fn to_be_bytes(self) -> [u8; 3] {
        let [lsb, mid, msb] = self.to_le_bytes();
        [msb, mid, lsb]
    }

    /// Returns the value of three data bytes, least significant first, or `None` if a top bit is
    /// set.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::U21;
    ///
    /// assert_eq!(U21::from_le_bytes([0x13, 0x31, 0x01]), U21::new(22_675));
    /// assert_eq!(U21::from_be_bytes([0x43, 0, 0]).map(U21::get), Some(0x43 << 14));
    /// assert_eq!(U21::from_le_bytes([0x80, 0, 0]), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_le_bytes(bytes: [u8; 3]) -> Option<Self> {
        match DataBytes::from_le_byte_array(bytes) {
            Some(septets) => Self::new(septets.get() as u32),
            None => None,
        }
    }

    /// Returns the value of three data bytes, most significant first, or `None` if a top bit is
    /// set.
    ///
    /// See [`from_le_bytes`](Self::from_le_bytes) for an example.
    #[inline]
    #[must_use]
    pub const fn from_be_bytes(bytes: [u8; 3]) -> Option<Self> {
        Self::from_le_bytes([bytes[2], bytes[1], bytes[0]])
    }
}

impl U7 {
    /// Returns `true` from 64 up: how a switch controller such as a pedal is read.
    ///
    /// The specification says to "recognize 0-63 as OFF and 64-127 as ON" (MIDI 1.0, Control
    /// Change).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    ///
    /// assert!(U7::new(64).unwrap().is_on());
    /// assert!(!U7::new(63).unwrap().is_on());
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_on(self) -> bool {
        self.0 >= 64
    }

    /// Returns the bytes as data bytes, or `None` if one has its top bit set.
    ///
    /// Use it where bytes from outside become data.
    ///
    /// # Examples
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

    /// Returns the byte with this value in its low seven bits and `top` as its top bit.
    ///
    /// A File Dump data byte carries a sample's sign this way (M1, File Dump).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    ///
    /// assert_eq!(U7::new(0x41).unwrap().with_top_bit(true), 0xC1);
    /// assert!(U7::has_top_bit(0xC1));
    /// assert!(!U7::has_top_bit(0x41));
    /// ```
    #[must_use]
    pub const fn with_top_bit(self, top: bool) -> u8 {
        self.get() | (top as u8) << 7
    }

    /// Returns `true` if `byte` has its top bit set, which a data byte cannot carry.
    ///
    /// See [`with_top_bit`](Self::with_top_bit) for an example.
    #[must_use]
    pub const fn has_top_bit(byte: u8) -> bool {
        byte >> 7 != 0
    }
}

/// The data byte as a position from 0 to 1: `value / 127`, rounded to the nearest `f64`.
///
/// Both ends are exact, and every data byte comes back unchanged through the other direction.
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

/// A position from 0 to 1 as the nearest data byte.
///
/// It is `round(n * 127)`, a half rounding away from zero, so the result is at most half a step
/// (`0.5 / 127`) from the position.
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

/// A 7-bit velocity as a position from 0 to 1: `value / 127`.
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

/// A velocity as the nearest data byte, `round(v * 127)`.
///
/// A velocity below `0.5 / 127` becomes 0, which in a Note On means Note Off (MIDI 1.0, Note On).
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

/// The 14-bit value as a position from 0 to 1: `value / 16383`, rounded to the nearest `f64`.
///
/// Both ends are exact, and every value comes back unchanged through the other direction.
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

/// A position from 0 to 1 as the nearest 14-bit value.
///
/// It is `round(n * 16383)`, a half rounding away from zero, so the result is at most half a step
/// (`0.5 / 16383`) from the position.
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
    /// Returns the data byte that starts `input`, and the bytes after it.
    ///
    /// Returns `None` if `input` is empty or that byte has its top bit set.
    ///
    /// # Examples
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

    /// Returns the `N` data bytes that start `input`, and the bytes after them.
    ///
    /// Returns `None` if `input` has fewer than `N` bytes or one has its top bit set.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    ///
    /// let (three, rest) = U7::split_first_chunk::<3>(&[1, 2, 3, 4]).unwrap();
    /// assert_eq!((three.map(U7::get), rest), ([1, 2, 3], &[4][..]));
    /// assert_eq!(U7::split_first_chunk::<3>(&[1, 2]), None);
    /// ```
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
    /// Returns the value of the two data bytes that start `input`, low byte first, and the rest.
    ///
    /// Returns `None` if `input` has fewer than two bytes, or one of the two has its top bit set.
    ///
    /// # Examples
    ///
    /// A pitch wheel at rest, then one more byte. The low byte comes first (MIDI 1.0 Pitch Bend
    /// Change):
    ///
    /// ```
    /// use tutti_midi1::U14;
    ///
    /// let (bend, rest) = U14::split_first_le_bytes(&[0x00, 0x40, 7]).unwrap();
    /// assert_eq!((bend, rest), (U14::CENTER, &[7][..]));
    /// assert_eq!(U14::split_first_le_bytes(&[0x00]), None);
    /// // The high byte first gives the same value from the bytes the other way round.
    /// let (same, _) = U14::split_first_be_bytes(&[0x40, 0x00]).unwrap();
    /// assert_eq!(same, U14::CENTER);
    /// ```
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

    /// Returns the value of the two data bytes that start `input`, high byte first, and the rest.
    ///
    /// Returns `None` if `input` has fewer than two bytes, or one of the two has its top bit set.
    /// See [`split_first_le_bytes`](Self::split_first_le_bytes) for an example.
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
    /// Returns the value of the three data bytes that start `input`, low byte first, and the rest.
    ///
    /// A Sample Dump number is in this order. Returns `None` if `input` has fewer than three bytes,
    /// or one of the three has its top bit set.
    ///
    /// # Examples
    ///
    /// A sample period of 22 675 ns, the period at 44.1 kHz, then one more byte:
    ///
    /// ```
    /// use tutti_midi1::data_types::U21;
    ///
    /// let (period, rest) = U21::split_first_le_bytes(&[0x13, 0x31, 0x01, 7]).unwrap();
    /// assert_eq!((period.get(), rest), (22_675, &[7][..]));
    /// let (same, _) = U21::split_first_be_bytes(&[0x01, 0x31, 0x13]).unwrap();
    /// assert_eq!(same, period);
    /// assert_eq!(U21::split_first_le_bytes(&[0x13, 0x31]), None);
    /// ```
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

    /// Returns the value of the three data bytes that start `input`, high byte first, and the rest.
    ///
    /// A MIDI Tuning channel mask is in this order. Returns `None` if `input` has fewer than three
    /// bytes, or one of the three has its top bit set. See
    /// [`split_first_le_bytes`](Self::split_first_le_bytes) for an example.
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
    /// Returns the value of the four data bytes that start `input`, low byte first, and the rest.
    ///
    /// A MUID, the number a MIDI-CI device goes by, is read this way. Returns `None` if `input` has
    /// fewer than four bytes, or one of the four has its top bit set.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::U28;
    ///
    /// let (value, rest) = U28::split_first_le_bytes(&[1, 0, 0, 0, 7]).unwrap();
    /// assert_eq!((value.get(), rest), (1, &[7][..]));
    /// assert_eq!(U28::split_first_le_bytes(&[1, 2, 3]), None);
    /// ```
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
