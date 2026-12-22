//! The Property Data of a message in its encoding (M2-103 §6.1.6, Table 12):
//! ASCII as it is, Mcoded7, or zlib compression (RFC 1950) then Mcoded7.

use alloc::vec::Vec;
use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::{TINFLStatus, decompress_to_vec_zlib_with_limit};
use tutti_units::Unit;

use tutti_midi_derive::TextEnum;

pub mod mcoded7;

/// The encoding of Property Data (M2-103 §6.1.6, Table 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum Mutual {
    /// Uncompressed and unencoded; 7-bit data.
    #[text("ASCII")]
    Ascii,
    /// Encoded with Mcoded7 (`mcoded7`).
    #[text("Mcoded7")]
    Mcoded7,
    /// Compressed with zlib (RFC 1950), then encoded with Mcoded7.
    #[text("zlib+Mcoded7")]
    ZlibMcoded7,
}

/// The zlib compression level of [`encode_body`]: 6, zlib's default.
const ZLIB_LEVEL: u8 = 6;

/// The most bytes a decoded body may have: the caller's bound on what a peer
/// can make it allocate, since a few bytes of zlib inflate to a great many (M2-103 §6.1.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a body limit (at least 1)", valid = |raw| raw >= 1))]
pub struct BodyLimit(usize);

/// A body that cannot be encoded or decoded (M2-103 §6.1.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum BodyError {
    /// ASCII Property Data holds 7-bit bytes only.
    #[error("byte {offset} is not 7-bit ASCII")]
    NotAscii {
        /// The offset of the byte.
        offset: usize,
    },
    /// The Mcoded7 layer is malformed.
    #[error("Mcoded7 data is not valid")]
    Mcoded7(#[from] mcoded7::Error),
    /// The decoded body is longer than the [`BodyLimit`].
    #[error("the decoded body is longer than {} bytes", .0.get())]
    TooLarge(BodyLimit),
    /// The zlib stream ends before its last block or its checksum.
    #[error("the zlib stream is truncated")]
    Truncated,
    /// The checksum at the end of the zlib stream is not the Adler-32 of the data
    /// (RFC 1950 §2.2).
    #[error("the zlib stream's Adler-32 checksum is wrong")]
    BadChecksum,
    /// The zlib header or the deflate data is invalid.
    #[error("the zlib stream is invalid")]
    BadStream,
}

/// Returns the bytes Property Data takes on the wire: `body` in `encoding`.
///
/// # Errors
///
/// [`BodyError::NotAscii`] for a byte past 7 bits in an ASCII body.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::encoding::{Mutual, encode_body};
///
/// assert_eq!(encode_body(Mutual::Ascii, b"{}").unwrap(), b"{}");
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

/// The body that Property Data on the wire carries in `encoding`, of at most
/// `limit` bytes.
///
/// For [`Mutual::ZlibMcoded7`] the wire is Mcoded7 decoded, then
/// inflated as a zlib stream, header and Adler-32 included. The inflation stops
/// at `limit`, so a bomb costs the caller `limit` bytes and no more.
///
/// # Errors
///
/// [`BodyError`] naming the layer that broke, and [`BodyError::TooLarge`]
/// for a body past `limit`.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::encoding::{BodyLimit, Mutual, decode_body, encode_body};
///
/// let wire = encode_body(Mutual::Mcoded7, &[0xFF, 0x00]).unwrap();
/// let limit = BodyLimit::new(16).unwrap();
/// assert_eq!(decode_body(Mutual::Mcoded7, &wire, limit).unwrap(), [0xFF, 0x00]);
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
