//! 7-bit data behind a length field: the data of the Profile Details and Profile
//! Specific Data messages.

use alloc::vec::Vec;
use tutti_midi1::data_types::U28;
use tutti_midi1::{U7, U14};

use tutti_midi1::data_format::first_non_seven_bit;

/// Why bytes are not Profile data.
///
/// See M2-101 §7.7.3 and §7.12 (Profile Specific Data).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum DataError {
    /// A byte has its top bit set: System Exclusive carries 7-bit data.
    #[error("a data byte has its top bit set")]
    NotSevenBit,
    /// More bytes than the message's length field holds.
    #[error("more data than the length field holds")]
    TooLong,
}

use core::marker::PhantomData;

mod sealed {
    pub trait Sealed {}
}

/// The wire field that counts the bytes of a [`SevenBitData`]: [`U14`] or [`U28`].
///
/// This trait is sealed: only those two types implement it.
///
/// See M2-101 §7.6 and §7.12 (Inquiry Target Data Length, Length of Following Profile Specific Data).
pub trait LengthField: sealed::Sealed + Copy {
    /// The most bytes the field holds.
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

/// Bytes that each fit in 7 bits, as carried in System Exclusive.
///
/// `L` is the length field that precedes the data on the wire: [`U14`] for the
/// Inquiry Target Data of a Reply to Profile Details Inquiry (at most 16383 bytes,
/// M2-101 §7.7.3), or [`U28`] for the data of a Profile Specific Data message (at
/// most 2^28 - 1 bytes, §7.12).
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
    /// [`DataError`] for a byte with its top bit set, or more than
    /// [`MAX_LEN`](Self::MAX_LEN) bytes.
    fn try_from(bytes: Vec<u8>) -> Result<Self, DataError> {
        L::from_len(bytes.len()).ok_or(DataError::TooLong)?;
        if first_non_seven_bit(&bytes).is_some() {
            return Err(DataError::NotSevenBit);
        }
        Ok(Self(bytes, PhantomData))
    }
}

impl<L: LengthField> SevenBitData<L> {
    /// The most bytes the length field `L` holds.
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
