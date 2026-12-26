//! Data of 7-bit bytes behind a length field, as Profile messages carry it.

use alloc::vec::Vec;
use tutti_midi1::data_types::U28;
use tutti_midi1::{U7, U14};

use tutti_midi1::data_format::first_non_seven_bit;

/// Why bytes cannot be Profile data (M2-101 §7.7.3, §7.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum DataError {
    /// A byte is 128 or more, which System Exclusive cannot carry.
    #[error("a data byte has its top bit set")]
    NotSevenBit,
    /// More bytes than the length field can count.
    #[error("more data than the length field holds")]
    TooLong,
}

use core::marker::PhantomData;

mod sealed {
    pub trait Sealed {}
}

/// The field that counts the bytes of a [`SevenBitData`]: [`U14`] or [`U28`]. Sealed.
///
/// See M2-101 §7.6 and §7.12.
pub trait LengthField: sealed::Sealed + Copy {
    /// The most bytes the field can count.
    const MAX_LEN: usize;

    /// Returns the field for `len` bytes, or `None` if `len` is more than the field holds.
    fn from_len(len: usize) -> Option<Self>;
}

impl sealed::Sealed for U14 {}

impl LengthField for U14 {
    const MAX_LEN: usize = U14::MAX.get() as usize;

    fn from_len(len: usize) -> Option<Self> {
        U14::from_len(len)
    }
}

impl sealed::Sealed for U28 {}

impl LengthField for U28 {
    const MAX_LEN: usize = U28::MAX.get() as usize;

    fn from_len(len: usize) -> Option<Self> {
        U28::from_len(len)
    }
}

/// Bytes each below 128, with a limit set by the length field `L`.
///
/// [`U14`] is the reply to a detail question (at most 16383 bytes, M2-101 §7.7.3), and [`U28`]
/// the data of a Profile Specific Data message (at most 2^28 - 1, §7.12).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::seven_bit::{DataError, SevenBitData};
/// use tutti_midi1::U14;
///
/// let data = SevenBitData::<U14>::try_from(vec![1, 2, 3]).unwrap();
/// assert_eq!(data.as_bytes(), [1, 2, 3]);
/// assert_eq!(data.into_bytes(), vec![1, 2, 3]);
/// let bad = SevenBitData::<U14>::try_from(vec![0x80]);
/// assert_eq!(bad, Err(DataError::NotSevenBit));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SevenBitData<L: LengthField>(Vec<u8>, PhantomData<L>);

impl<L: LengthField> Default for SevenBitData<L> {
    /// No data: a length field of zero.
    fn default() -> Self {
        Self(Vec::new(), PhantomData)
    }
}

impl<L: LengthField> TryFrom<Vec<u8>> for SevenBitData<L> {
    type Error = DataError;

    /// Creates the data from `bytes`.
    ///
    /// # Errors
    ///
    /// Returns [`DataError`] for a byte of 128 or more, or more than [`MAX_LEN`](Self::MAX_LEN)
    /// bytes.
    fn try_from(bytes: Vec<u8>) -> Result<Self, DataError> {
        L::from_len(bytes.len()).ok_or(DataError::TooLong)?;
        if first_non_seven_bit(&bytes).is_some() {
            return Err(DataError::NotSevenBit);
        }
        Ok(Self(bytes, PhantomData))
    }
}

impl<L: LengthField> SevenBitData<L> {
    /// The most bytes the field `L` counts.
    pub const MAX_LEN: usize = L::MAX_LEN;

    /// Returns the bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The length as the wire field that carries it.
    pub(crate) fn wire_len(&self) -> L {
        L::from_len(self.0.len()).expect("the data was checked to fit the length field")
    }

    /// Returns the bytes, consuming the data.
    ///
    /// See the [`SevenBitData`] example.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// The four bytes as data: they are 7-bit and fit the length field by type.
impl From<[U7; 4]> for SevenBitData<U14> {
    fn from(bytes: [U7; 4]) -> Self {
        Self(bytes.map(U7::get).to_vec(), PhantomData)
    }
}

impl<L: LengthField> AsRef<[u8]> for SevenBitData<L> {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}
