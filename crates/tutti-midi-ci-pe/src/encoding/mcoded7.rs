//! Mcoded7, a way to send full 8-bit bytes as 7-bit MIDI data (M2-103 §6.1.7).
//!
//! It comes from the File Dump format of MIDI 1.0. Use [`encode_vec`] and [`decode_vec`].
//! [`encode`] and [`decode`] write into your own slice, for when you must not allocate.
//!
//! # Examples
//!
//! Three bytes, packed and unpacked:
//!
//! ```
//! use tutti_midi_ci_pe::encoding::mcoded7::{decode_vec, encode_vec};
//!
//! let wire = encode_vec(&[0x80, 0x01, 0xFF]);
//! // The first byte carries the top bit of each of the three that follow.
//! assert_eq!(wire, [0x50, 0x00, 0x01, 0x7F]);
//! assert_eq!(decode_vec(&wire), Ok(vec![0x80, 0x01, 0xFF]));
//! ```
//!
//! # Layout
//!
//! Each group of up to seven data bytes is written as a sign byte, then the low seven bits of
//! each.
//!
//! The sign byte has the first byte's top bit at bit 6, the second's at bit 5, down to the
//! seventh's at bit 0. Unused bits of a short last group are zero.

use alloc::vec;
use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_midi1::data_format::first_non_seven_bit;
use tutti_midi1::sysex::eight_bit;

/// Why bytes could not be packed or unpacked (M2-103 §6.1.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The output slice is shorter than the result.
    #[error("the output holds {have} bytes and the result takes {need}")]
    OutputTooShort {
        /// Bytes the result takes.
        need: usize,
        /// Bytes the output has room for.
        have: usize,
    },
    /// A packed byte has its top bit set.
    #[error("encoded byte {offset} has its top bit set")]
    NotSevenBit {
        /// Where the byte is.
        offset: usize,
    },
    /// The packed bytes end with a sign byte that has no data after it.
    #[error("the encoded input ends after a sign byte")]
    Truncated,
}

/// Returns how many bytes `data_len` data bytes take once packed.
///
/// # Examples
///
/// Each group of up to seven bytes costs one more:
///
/// ```
/// use tutti_midi_ci_pe::encoding::mcoded7::encoded_len;
///
/// assert_eq!(encoded_len(7), 8);
/// assert_eq!(encoded_len(8), 10);
/// ```
#[must_use]
pub const fn encoded_len(data_len: usize) -> usize {
    eight_bit::encoded_len(data_len)
}

/// Returns how many data bytes `encoded_len` packed bytes give, or `None` for an impossible length.
///
/// # Examples
///
/// Nine bytes would end with a lone sign byte:
///
/// ```
/// use tutti_midi_ci_pe::encoding::mcoded7::decoded_len;
///
/// assert_eq!(decoded_len(8), Some(7));
/// assert_eq!(decoded_len(9), None);
/// ```
#[must_use]
pub const fn decoded_len(encoded_len: usize) -> Option<usize> {
    eight_bit::decoded_len(encoded_len)
}

/// Packs `data` into `out`, and returns how many bytes were written.
///
/// # Errors
///
/// Returns [`Error::OutputTooShort`] if `out` is shorter than [`encoded_len`]`(data.len())`.
///
/// # Examples
///
/// The first byte written holds the top bits:
///
/// ```
/// use tutti_midi_ci_pe::encoding::mcoded7::{encode, Error};
///
/// let mut out = [0; 4];
/// assert_eq!(encode(&[0x80, 0x01, 0xFF], &mut out), Ok(4));
/// assert_eq!(out, [0x50, 0x00, 0x01, 0x7F]);
///
/// let short = encode(&[1, 2, 3], &mut [0; 3]);
/// assert_eq!(short, Err(Error::OutputTooShort { need: 4, have: 3 }));
/// ```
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

/// Unpacks `wire` into `out`, and returns how many bytes were written.
///
/// Unused sign bits of a short last group are ignored.
///
/// # Errors
///
/// Returns [`Error::NotSevenBit`] for a byte with its top bit set, and [`Error::Truncated`] if the
/// input ends after a sign byte. Returns [`Error::OutputTooShort`] if `out` is shorter than
/// [`decoded_len`]`(wire.len())`.
///
/// # Examples
///
/// Three bytes come back from four:
///
/// ```
/// use tutti_midi_ci_pe::encoding::mcoded7::{decode, Error};
///
/// let mut out = [0; 3];
/// assert_eq!(decode(&[0x50, 0x00, 0x01, 0x7F], &mut out), Ok(3));
/// assert_eq!(out, [0x80, 0x01, 0xFF]);
///
/// assert_eq!(decode(&[0x80, 0], &mut out), Err(Error::NotSevenBit { offset: 0 }));
/// assert_eq!(decode(&[0x00], &mut out), Err(Error::Truncated));
/// ```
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

/// Packs `data` into a new `Vec`.
///
/// # Examples
///
/// Two bytes become three:
///
/// ```
/// use tutti_midi_ci_pe::encoding::mcoded7::encode_vec;
///
/// assert_eq!(encode_vec(&[0x80, 0x80]), [0x60, 0x00, 0x00]);
/// ```
#[must_use]
pub fn encode_vec(data: &[u8]) -> Vec<u8> {
    eight_bit::encode(data).map(U7::get).collect()
}

/// Unpacks `wire` into a new `Vec`.
///
/// # Errors
///
/// Returns [`Error::NotSevenBit`] or [`Error::Truncated`], as [`decode`] does.
///
/// # Examples
///
/// A lone sign byte is incomplete:
///
/// ```
/// use tutti_midi_ci_pe::encoding::mcoded7::{decode_vec, Error};
///
/// assert_eq!(decode_vec(&[0x40, 0x00]), Ok(vec![0x80]));
/// assert_eq!(decode_vec(&[0x40]), Err(Error::Truncated));
/// ```
pub fn decode_vec(wire: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = vec![0; decoded_len(wire.len()).ok_or(Error::Truncated)?];
    decode(wire, &mut out)?;
    Ok(out)
}
