//! The bounded text of a UMP Stream: Endpoint Name, Product Instance Id and
//! Function Block Name, held without allocating.

use alloc::borrow::{Cow, ToOwned};
use alloc::string::String;
use core::fmt;
use core::str::FromStr;

use crate::unicode::BoundedText;
use crate::unicode::BoundedTextError;
use unicode_normalization::{UnicodeNormalization, is_nfc};

/// Why a text is not a [`ProductInstanceId`].
///
/// M2-104 section 7.1.5 (Product Instance Id Notification Message).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum InstanceIdError {
    /// The text holds a character outside ASCII `32..=126` (a NUL included).
    #[error("the text holds a byte outside printable ASCII (32 to 126)")]
    NotPrintableAscii,
    /// The bytes are not UTF-8.
    #[error("the bytes are not UTF-8")]
    NotUtf8,
    /// The text is longer than the Id's bound.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// Why a text is not a [`Name`].
///
/// M2-104 sections 7.1.4 and 7.1.9 (Endpoint and Function Block Name Notifications) and section 1.8 (Unicode in Message Fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum NameError {
    /// The text is not in Unicode Normalization Form C (M2-104 section 1.8).
    #[error("the text is not in Unicode Normalization Form C")]
    NotNfc,
    /// The text holds a NUL or a leading Byte Order Mark, or is longer than the name's bound.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// A UTF-8 name of at most `N` bytes, stored inline (no allocation).
///
/// It cannot contain a NUL, because a NUL marks the end of a name on the wire
/// (M2-104 section 7.1.4), and it must be in Unicode Normalization Form C with no
/// leading Byte Order Mark (section 1.8). [`Name::new`] returns an error for text that
/// breaks either rule or is longer than `N` bytes; it does not convert. Normalize the
/// text first if you need to (for example with the `unicode-normalization` crate).
/// [`EndpointName`] and [`FunctionBlockName`] are the two sizes.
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

/// The bytes of an Endpoint Name (M2-104 section 7.1.4), which is also the capacity
/// of the assembler that reads one.
pub const ENDPOINT_NAME_BYTES: usize = 98;

/// The bytes of a Function Block Name (M2-104 section 7.1.9).
pub const FUNCTION_BLOCK_NAME_BYTES: usize = 91;

/// The bytes of a Product Instance Id (M2-104 section 7.1.5).
pub const PRODUCT_INSTANCE_ID_BYTES: usize = 42;

/// An Endpoint Name: at most 98 bytes, a Start, five Continue and an End
/// packet of 14 bytes (M2-104 section 7.1.4).
pub type EndpointName = Name<ENDPOINT_NAME_BYTES>;

/// A Function Block Name: at most 91 bytes.
///
/// M2-104 section 7.1.9 bounds the name at 91 bytes, whether it is one Complete
/// message or a Start, up to five Continue messages and an End. A Function
/// Block Name packet carries 13 bytes, and 7 x 13 = 91, one less than an
/// Endpoint Name's 98 (7 x 14).
pub type FunctionBlockName = Name<FUNCTION_BLOCK_NAME_BYTES>;

impl<const N: usize> Name<N> {
    /// The empty name: a Function Block with no name is still answered with one (M2-104
    /// section 7.1.9: "one Function Block Name Notification message per Function Block"), and an
    /// empty text is one `Complete` packet of zeros.
    pub const EMPTY: Self = {
        let Ok(text) = BoundedText::new("") else {
            panic!("the empty text is a BoundedText with no minimum");
        };
        Self(text)
    };

    /// The name, or why the text is not one.
    ///
    /// # Errors
    ///
    /// [`BoundedTextError::Bom`] for a leading Byte Order Mark, [`BoundedTextError::Nul`] for
    /// a NUL, [`BoundedTextError::TooLong`] when the text is longer than `N` bytes (each as
    /// [`NameError::Text`]), and [`NameError::NotNfc`] for text that is not in NFC (section 1.8).
    pub fn new(text: &str) -> Result<Self, NameError> {
        let held = text.parse().map(Self)?;
        if is_nfc(text) {
            Ok(held)
        } else {
            Err(NameError::NotNfc)
        }
    }

    /// Creates a name from `text`, converting it to NFC (section 1.8) and cutting it at a
    /// character boundary if it is longer than `N` bytes. The result may differ from
    /// `text`; do not use it to identify anything, because two longer names that share a
    /// prefix share this name. For a name a user typed or a peer sent, use
    /// [`new`](Self::new), which refuses a longer one and text that is not composed.
    ///
    /// # Errors
    ///
    /// [`BoundedTextError::Bom`] for a leading Byte Order Mark and [`BoundedTextError::Nul`] for a
    /// NUL anywhere in the text, the cut-off tail included, which no name holds; never for
    /// length.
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

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// The text's bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_str().as_bytes()
    }

    /// Whether the name is empty.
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

/// A Product Instance Id: ASCII `32..=126`, at most 42 bytes, a Start, one
/// Continue and an End packet of 14 bytes (M2-104 section 7.1.5). It may be empty.
///
/// With the `serde` feature it is its text, read back through
/// [`FromStr`].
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
    /// The Id, or why the text is not one.
    ///
    /// # Errors
    ///
    /// [`InstanceIdError::NotPrintableAscii`] for any byte outside `32..=126`
    /// (a NUL included), [`InstanceIdError::Text`] past 42 bytes.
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
    pub fn new(text: &str) -> Result<Self, InstanceIdError> {
        if !text.bytes().all(|b| (32..=126).contains(&b)) {
            return Err(InstanceIdError::NotPrintableAscii);
        }
        Ok(text.parse().map(Self)?)
    }

    /// The Id a Stream message's `bytes` hold.
    ///
    /// # Errors
    ///
    /// [`InstanceIdError::NotUtf8`] for bytes that are not UTF-8, else as [`new`](Self::new).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, InstanceIdError> {
        Self::new(core::str::from_utf8(bytes).map_err(|_| InstanceIdError::NotUtf8)?)
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// The text's bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_str().as_bytes()
    }

    /// Whether the Id is empty.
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
