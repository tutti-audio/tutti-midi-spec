//! Mcoded7, the encoding that carries 8-bit data in 7-bit bytes (M2-103 §6.1.7,
//! after the File Dump format of the MIDI 1.0 specification).
//!
//! Each group of up to seven data bytes becomes a sign byte and the low seven
//! bits of each data byte. The sign byte holds the top bits: the first data byte's
//! at bit 6, the second's at bit 5, and so on down to the seventh's at bit 0. A
//! last group of fewer than seven bytes is written the same way, its unused sign
//! bits zero, so `n` data bytes take [`encoded_len`]`(n)` bytes.
//!
//! The functions work over slices and the caller supplies the output, so nothing
//! here allocates; [`encode_vec`] and [`decode_vec`] allocate the output for you. Prefer them
//! unless you must not allocate.
//!
//! ```
//! use tutti_midi_ci_pe::encoding::mcoded7;
//!
//! let mut wire = [0u8; 4];
//! assert_eq!(mcoded7::encode(&[0x80, 0x01, 0xFF], &mut wire), Ok(4));
//! assert_eq!(wire, [0x50, 0x00, 0x01, 0x7F]);
//! assert_eq!(mcoded7::decode_vec(&wire), Ok(vec![0x80, 0x01, 0xFF]));
//! ```

use alloc::vec;
use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_midi1::data_format::first_non_seven_bit;
use tutti_midi1::sysex::eight_bit;

/// Why a buffer could not be encoded or decoded (M2-103 §6.1.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The output slice is shorter than the result.
    #[error("the output holds {have} bytes and the result takes {need}")]
    OutputTooShort {
        /// Bytes the result takes.
        need: usize,
        /// Bytes the output holds.
        have: usize,
    },
    /// A byte of the encoded input has its top bit set.
    #[error("encoded byte {offset} has its top bit set")]
    NotSevenBit {
        /// The offset of the byte.
        offset: usize,
    },
    /// The input ends after a group's sign byte, which a group has data after.
    #[error("the encoded input ends after a sign byte")]
    Truncated,
}

/// The bytes `data_len` data bytes take once encoded.
#[must_use]
pub const fn encoded_len(data_len: usize) -> usize {
    eight_bit::encoded_len(data_len)
}

/// The data bytes an encoded input of `encoded_len` bytes holds, or `None`
/// when no data encodes to that length.
#[must_use]
pub const fn decoded_len(encoded_len: usize) -> Option<usize> {
    eight_bit::decoded_len(encoded_len)
}

/// Encodes `data` into `out`, and returns the bytes written.
///
/// # Errors
///
/// [`Error::OutputTooShort`] when `out` is shorter than
/// [`encoded_len`]`(data.len())`.
pub fn encode(data: &[u8], out: &mut [u8]) -> Result<usize, Error> {
    let need = encoded_len(data.len());
    if out.len() < need {
        return Err(Error::OutputTooShort {
            need,
            have: out.len(),
        });
    }
    for (slot, byte) in out.iter_mut().zip(eight_bit::encode(data)) {
        *slot = byte.get();
    }
    Ok(need)
}

/// Decodes the Mcoded7 bytes `wire` into `out`, and returns the bytes written.
///
/// The unused sign bits of a short last group are ignored.
///
/// # Errors
///
/// [`Error::NotSevenBit`] for a byte with its top bit set,
/// [`Error::Truncated`] for an input that ends after a sign byte, and
/// [`Error::OutputTooShort`] when `out` is shorter than
/// [`decoded_len`]`(wire.len())`.
pub fn decode(wire: &[u8], out: &mut [u8]) -> Result<usize, Error> {
    if let Some(at) = first_non_seven_bit(wire) {
        return Err(Error::NotSevenBit { offset: at });
    }
    let need = decoded_len(wire.len()).ok_or(Error::Truncated)?;
    if out.len() < need {
        return Err(Error::OutputTooShort {
            need,
            have: out.len(),
        });
    }
    let data = eight_bit::decode(wire).ok_or(Error::Truncated)?;
    for (slot, byte) in out.iter_mut().zip(data) {
        *slot = byte;
    }
    Ok(need)
}

/// [`encode`] into a new `Vec`.
#[must_use]
pub fn encode_vec(data: &[u8]) -> Vec<u8> {
    eight_bit::encode(data).map(U7::get).collect()
}

/// [`decode`] into a new `Vec`.
///
/// # Errors
///
/// [`Error::NotSevenBit`] or [`Error::Truncated`], as [`decode`].
pub fn decode_vec(wire: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = vec![0; decoded_len(wire.len()).ok_or(Error::Truncated)?];
    decode(wire, &mut out)?;
    Ok(out)
}
