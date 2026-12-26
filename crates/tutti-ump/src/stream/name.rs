//! The names a UMP Stream carries: Endpoint Name, Product Instance Id and Function Block Name,
//! kept without allocating.

use alloc::borrow::{Cow, ToOwned};
use alloc::string::String;
use core::fmt;
use core::str::FromStr;

use crate::unicode::BoundedText;
use crate::unicode::BoundedTextError;
use unicode_normalization::{UnicodeNormalization, is_nfc};

/// Why a text is not a [`ProductInstanceId`].
///
/// It has a character other than printable ASCII, is not UTF-8, or is longer than 42 bytes.
///
/// M2-104 section 7.1.5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum InstanceIdError {
    /// A character outside ASCII 32 to 126, such as a NUL or `é`.
    #[error("the text holds a byte outside printable ASCII (32 to 126)")]
    NotPrintableAscii,
    /// The bytes are not UTF-8.
    #[error("the bytes are not UTF-8")]
    NotUtf8,
    /// The text is longer than 42 bytes.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// Why a text is not a [`Name`].
///
/// It holds a NUL or a leading byte order mark, is too long, or spells an accented letter as a
/// letter followed by a separate accent.
///
/// M2-104 sections 1.8, 7.1.4 and 7.1.9.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum NameError {
    /// The text is not in Unicode Normalization Form C (NFC), where an accented letter is one
    /// character, not a letter followed by an accent.
    #[error("the text is not in Unicode Normalization Form C")]
    NotNfc,
    /// It holds a NUL or a leading byte order mark, or is too long.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// A name of at most `N` bytes of UTF-8, stored inline.
///
/// You use it as [`EndpointName`] (the device's name) or [`FunctionBlockName`] (the name of one
/// part of it). [`new`](Self::new) refuses text that would not survive the trip:
///
/// - a NUL, because a NUL marks the end of a name (M2-104 section 7.1.4);
/// - a leading byte order mark (U+FEFF);
/// - text not in Unicode Normalization Form C (NFC), where an accented letter is one character,
///   not a letter followed by an accent (section 1.8);
/// - more than `N` bytes.
///
/// It does not convert. Normalize first if you need to, for example with the
/// `unicode-normalization` crate, or use [`truncated`](Self::truncated).
///
/// With the `serde` feature it is its text, read back through [`FromStr`].
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::EndpointName;
///
/// let name = EndpointName::new("Piano").unwrap();
/// assert_eq!(name.as_str(), "Piano");
/// assert!(EndpointName::new("a\0b").is_err());
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "String", into = "String"))]
pub struct Name<const N: usize>(BoundedText<0, N>);

/// The longest Endpoint Name, in bytes (M2-104 section 7.1.4).
pub const ENDPOINT_NAME_BYTES: usize = 98;

/// The longest Function Block Name, in bytes (M2-104 section 7.1.9).
pub const FUNCTION_BLOCK_NAME_BYTES: usize = 91;

/// The longest Product Instance Id, in bytes (M2-104 section 7.1.5).
pub const PRODUCT_INSTANCE_ID_BYTES: usize = 42;

/// The name of a device's Endpoint: at most 98 bytes.
///
/// That is seven packets of 14 bytes (M2-104 section 7.1.4).
pub type EndpointName = Name<ENDPOINT_NAME_BYTES>;

/// The name of a Function Block: at most 91 bytes.
///
/// That is seven packets of 13 bytes, one byte less per packet than an [`EndpointName`] because
/// each packet also says which block it names (M2-104 section 7.1.9).
pub type FunctionBlockName = Name<FUNCTION_BLOCK_NAME_BYTES>;

impl<const N: usize> Name<N> {
    /// The empty name.
    ///
    /// A Function Block with no name is still answered with one (M2-104 section 7.1.9). It travels
    /// as one `Complete` packet of zeros.
    pub const EMPTY: Self = {
        let Ok(text) = BoundedText::new("") else {
            panic!("the empty text is a BoundedText with no minimum");
        };
        Self(text)
    };

    /// Creates a name from `text`.
    ///
    /// # Errors
    ///
    /// Returns [`NameError::Text`] with [`BoundedTextError::Nul`] for a NUL,
    /// [`BoundedTextError::Bom`] for a leading byte order mark, or [`BoundedTextError::TooLong`] for
    /// more than `N` bytes. Returns [`NameError::NotNfc`] for text that is not in NFC.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::stream::{EndpointName, NameError};
    ///
    /// assert!(EndpointName::new("Caf\u{e9}").is_ok());
    /// // The same word spelled as "e" plus a combining accent is refused.
    /// assert_eq!(EndpointName::new("Cafe\u{301}"), Err(NameError::NotNfc));
    /// ```
    pub fn new(text: &str) -> Result<Self, NameError> {
        let kept = text.parse().map(Self)?;
        if is_nfc(text) {
            Ok(kept)
        } else {
            Err(NameError::NotNfc)
        }
    }

    /// Creates a name from `text`, converting it to NFC and cutting it to `N` bytes.
    ///
    /// The cut falls between characters. The result may differ from `text`, so do not identify
    /// anything by it: two long names with the same start give the same name. To accept a name a
    /// user typed or a device sent, use [`new`](Self::new).
    ///
    /// # Errors
    ///
    /// Returns [`NameError::Text`] for a NUL anywhere in `text`, even in the part cut off, or for a
    /// leading byte order mark. Length is never an error.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::stream::FunctionBlockName;
    ///
    /// let name = FunctionBlockName::truncated(&"a".repeat(200)).unwrap();
    /// assert_eq!(name.as_str(), "a".repeat(91));
    /// assert!(FunctionBlockName::truncated("a\0").is_err());
    /// ```
    pub fn truncated(text: &str) -> Result<Self, NameError> {
        let composed: Cow<'_, str> = if is_nfc(text) {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(text.nfc().collect::<String>())
        };
        let mut end = composed.len().min(N);
        while !composed.is_char_boundary(end) {
            end -= 1;
        }
        if composed.contains('\0') {
            return Err(BoundedTextError::Nul.into());
        }
        if composed.starts_with('\u{FEFF}') {
            return Err(BoundedTextError::Bom.into());
        }
        Self::new(&composed[..end])
    }

    /// Returns the text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Returns the text as bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_str().as_bytes()
    }

    /// Returns `true` if the name is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.as_str().is_empty()
    }
}

impl<const N: usize> fmt::Debug for Name<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<const N: usize> fmt::Display for Name<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<const N: usize> AsRef<[u8]> for Name<N> {
    fn as_ref(&self) -> &[u8] {
        self.0.as_str().as_bytes()
    }
}

impl<const N: usize> AsRef<str> for Name<N> {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl<const N: usize> TryFrom<String> for Name<N> {
    type Error = NameError;

    fn try_from(text: String) -> Result<Self, NameError> {
        Self::new(&text)
    }
}

impl<const N: usize> From<Name<N>> for String {
    fn from(name: Name<N>) -> Self {
        name.as_str().to_owned()
    }
}

impl<const N: usize> FromStr for Name<N> {
    type Err = NameError;

    fn from_str(text: &str) -> Result<Self, NameError> {
        Self::new(text)
    }
}

/// A device's serial number or similar: printable ASCII, at most 42 bytes.
///
/// It tells apart two devices of the same model. It may be empty. It travels in up to three
/// packets (M2-104 section 7.1.5).
///
/// With the `serde` feature it is its text, read back through [`FromStr`].
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::ProductInstanceId;
///
/// let id = ProductInstanceId::new("SN-0001").unwrap();
/// assert_eq!(id.as_str(), "SN-0001");
/// assert!(ProductInstanceId::new("caf\u{e9}").is_err());
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "String", into = "String"))]
pub struct ProductInstanceId(BoundedText<0, PRODUCT_INSTANCE_ID_BYTES>);

impl From<ProductInstanceId> for String {
    fn from(id: ProductInstanceId) -> Self {
        id.as_str().to_owned()
    }
}

impl TryFrom<String> for ProductInstanceId {
    type Error = InstanceIdError;

    fn try_from(text: String) -> Result<Self, InstanceIdError> {
        Self::new(&text)
    }
}

impl ProductInstanceId {
    /// Creates an Id from `text`.
    ///
    /// # Errors
    ///
    /// Returns [`InstanceIdError::NotPrintableAscii`] for any byte outside 32 to 126 (a NUL
    /// included), and [`InstanceIdError::Text`] for more than 42 bytes.
    ///
    /// # Examples
    ///
    /// See the example on [`ProductInstanceId`].
    pub fn new(text: &str) -> Result<Self, InstanceIdError> {
        if !text.bytes().all(|b| (32..=126).contains(&b)) {
            return Err(InstanceIdError::NotPrintableAscii);
        }
        Ok(text.parse().map(Self)?)
    }

    /// Creates an Id from bytes.
    ///
    /// Zero bytes are not trimmed, so the padding of a packet is refused. To join packets, use
    /// [`TextAssembler`](crate::stream::TextAssembler).
    ///
    /// # Errors
    ///
    /// Returns [`InstanceIdError::NotUtf8`] for bytes that are not UTF-8, and otherwise as
    /// [`new`](Self::new).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::stream::ProductInstanceId;
    ///
    /// assert_eq!(ProductInstanceId::from_bytes(b"SN-1").unwrap().as_str(), "SN-1");
    /// assert!(ProductInstanceId::from_bytes(b"SN-1\0\0").is_err());
    /// ```
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, InstanceIdError> {
        Self::new(core::str::from_utf8(bytes).map_err(|_| InstanceIdError::NotUtf8)?)
    }

    /// Returns the text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Returns the text as bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_str().as_bytes()
    }

    /// Returns `true` if the Id is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.as_str().is_empty()
    }
}

impl fmt::Debug for ProductInstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for ProductInstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl AsRef<[u8]> for ProductInstanceId {
    fn as_ref(&self) -> &[u8] {
        self.0.as_str().as_bytes()
    }
}

impl AsRef<str> for ProductInstanceId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl FromStr for ProductInstanceId {
    type Err = InstanceIdError;

    fn from_str(text: &str) -> Result<Self, InstanceIdError> {
        Self::new(text)
    }
}

#[cfg(test)]
mod tests;
