//! Packs a message's data for sending and unpacks it on arrival (M2-103 §6.1.6, Table 12).
//!
//! The choices are plain ASCII, Mcoded7, or zlib compression (RFC 1950) then Mcoded7.
//!
//! # Examples
//!
//! A round trip:
//!
//! ```
//! use tutti_midi_ci_pe::encoding::{decode_body, encode_body, BodyLimit, Mutual};
//!
//! let limit = BodyLimit::new(64).unwrap();
//! let wire = encode_body(Mutual::Mcoded7, &[0xF0, 0x0F]).unwrap();
//! assert!(wire.is_ascii());
//! assert_eq!(decode_body(Mutual::Mcoded7, &wire, limit).unwrap(), [0xF0, 0x0F]);
//! ```

use alloc::vec::Vec;
use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::{TINFLStatus, decompress_to_vec_zlib_with_limit};
use tutti_units::Unit;

use tutti_midi_derive::TextEnum;

pub mod mcoded7;

/// How the data of a message is packed (M2-103 §6.1.6, Table 12).
///
/// MIDI data bytes have only 7 bits, so other bytes need packing. This is the header's
/// `mutualEncoding`.
///
/// # Examples
///
/// The names are those of the spec:
///
/// ```
/// use tutti_midi_ci_pe::encoding::Mutual;
///
/// assert_eq!(Mutual::ZlibMcoded7.as_str(), "zlib+Mcoded7");
/// assert_eq!(Mutual::new("Mcoded7"), Some(Mutual::Mcoded7));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum Mutual {
    /// Plain 7-bit data, sent as it is.
    #[text("ASCII")]
    Ascii,
    /// Any bytes, packed with [`mcoded7`].
    #[text("Mcoded7")]
    Mcoded7,
    /// Compressed with zlib (RFC 1950), then packed with Mcoded7.
    #[text("zlib+Mcoded7")]
    ZlibMcoded7,
}

/// The zlib compression level of [`encode_body`]: 6, zlib's default.
const ZLIB_LEVEL: u8 = 6;

/// The most bytes that unpacking one message's data may produce, at least 1 (M2-103 §6.1.6).
///
/// A few compressed bytes can grow enormously, and the other device chooses them. This bounds
/// the memory it can make you use.
///
/// # Examples
///
/// 0 is not a limit:
///
/// ```
/// use tutti_midi_ci_pe::encoding::BodyLimit;
///
/// assert!(BodyLimit::new(1 << 20).is_some());
/// assert!(BodyLimit::new(0).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a body limit (at least 1)", valid = |raw| raw >= 1))]
pub struct BodyLimit(usize);

/// Why data could not be packed or unpacked (M2-103 §6.1.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum BodyError {
    /// Plain data has a byte that is not 7-bit ASCII.
    #[error("byte {offset} is not 7-bit ASCII")]
    NotAscii {
        /// Where the byte is.
        offset: usize,
    },
    /// The Mcoded7 packing is malformed.
    #[error("Mcoded7 data is not valid")]
    Mcoded7(#[from] mcoded7::Error),
    /// The unpacked data is longer than the limit.
    #[error("the decoded body is longer than {} bytes", .0.get())]
    TooLarge(BodyLimit),
    /// The zlib data ends before its last block or its checksum.
    #[error("the zlib stream is truncated")]
    Truncated,
    /// The zlib checksum (Adler-32, RFC 1950 §2.2) does not match the data.
    #[error("the zlib stream's Adler-32 checksum is wrong")]
    BadChecksum,
    /// The zlib data is invalid.
    #[error("the zlib stream is invalid")]
    BadStream,
}

/// Packs `body` with `encoding`, giving the bytes to send.
///
/// # Errors
///
/// Returns [`BodyError::NotAscii`] if the encoding is [`Mutual::Ascii`] and a byte is above 127.
///
/// # Examples
///
/// Plain text passes unchanged, and other bytes are refused unless packed:
///
/// ```
/// use tutti_midi_ci_pe::encoding::{encode_body, BodyError, Mutual};
///
/// assert_eq!(encode_body(Mutual::Ascii, b"{}").unwrap(), b"{}");
/// assert_eq!(
///     encode_body(Mutual::Ascii, &[0xFF]),
///     Err(BodyError::NotAscii { offset: 0 })
/// );
/// assert_eq!(encode_body(Mutual::Mcoded7, &[0xFF]).unwrap(), [0x40, 0x7F]);
/// ```
pub fn encode_body(encoding: Mutual, body: &[u8]) -> Result<Vec<u8>, BodyError> {
    match encoding {
        Mutual::Ascii => {
            ascii(body)?;
            Ok(body.to_vec())
        }
        Mutual::Mcoded7 => Ok(mcoded7::encode_vec(body)),
        Mutual::ZlibMcoded7 => Ok(mcoded7::encode_vec(&compress_to_vec_zlib(body, ZLIB_LEVEL))),
    }
}

/// Unpacks received bytes with `encoding`, giving at most `limit` bytes.
///
/// For [`Mutual::ZlibMcoded7`] the Mcoded7 is removed first, then the zlib data is inflated and
/// its checksum checked. Inflating stops at the limit.
///
/// # Errors
///
/// Returns a [`BodyError`] that says which layer failed, or [`BodyError::TooLarge`] if the data
/// is longer than `limit`.
///
/// # Examples
///
/// The limit counts the unpacked bytes:
///
/// ```
/// use tutti_midi_ci_pe::encoding::{decode_body, encode_body, BodyError, BodyLimit, Mutual};
///
/// let wire = encode_body(Mutual::ZlibMcoded7, &[0; 1000]).unwrap();
/// assert!(wire.len() < 100);
///
/// let enough = BodyLimit::new(1000).unwrap();
/// assert_eq!(decode_body(Mutual::ZlibMcoded7, &wire, enough).unwrap(), [0; 1000]);
///
/// let small = BodyLimit::new(999).unwrap();
/// assert_eq!(
///     decode_body(Mutual::ZlibMcoded7, &wire, small),
///     Err(BodyError::TooLarge(small))
/// );
/// ```
pub fn decode_body(encoding: Mutual, wire: &[u8], limit: BodyLimit) -> Result<Vec<u8>, BodyError> {
    let body = match encoding {
        Mutual::Ascii => {
            ascii(wire)?;
            wire.to_vec()
        }
        Mutual::Mcoded7 => mcoded7::decode_vec(wire)?,
        Mutual::ZlibMcoded7 => {
            let compressed = mcoded7::decode_vec(wire)?;
            // The inflation itself stops at the limit.
            return decompress_to_vec_zlib_with_limit(&compressed, limit.get()).map_err(
                |e| match e.status {
                    TINFLStatus::HasMoreOutput => BodyError::TooLarge(limit),
                    TINFLStatus::Adler32Mismatch => BodyError::BadChecksum,
                    TINFLStatus::FailedCannotMakeProgress | TINFLStatus::NeedsMoreInput => {
                        BodyError::Truncated
                    }
                    _ => BodyError::BadStream,
                },
            );
        }
    };
    if body.len() > limit.get() {
        return Err(BodyError::TooLarge(limit));
    }
    Ok(body)
}

fn ascii(bytes: &[u8]) -> Result<(), BodyError> {
    match bytes.iter().position(|b| !b.is_ascii()) {
        Some(at) => Err(BodyError::NotAscii { offset: at }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests;
