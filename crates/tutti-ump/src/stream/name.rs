//! The bounded text of a UMP Stream: Endpoint Name, Product Instance Id and
//! Function Block Name, held without allocating.

use alloc::borrow::{Cow, ToOwned};
use alloc::string::String;
use core::fmt;
use core::str::FromStr;

use crate::{BoundedText, BoundedTextError};
use unicode_normalization::{UnicodeNormalization, is_nfc};

/// Why a text is not a [`ProductInstanceId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum InstanceIdError {
    /// The text holds a character outside ASCII `32..=126` (a NUL included).
    #[error("the text holds a byte outside printable ASCII (32 to 126)")]
    NotPrintableAscii,
    /// The text is longer than the Id's bound.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// Why a text is not a [`Name`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum NameError {
    /// The text is not in Unicode Normalization Form C (M2-104 §1.8).
    #[error("the text is not in Unicode Normalization Form C")]
    NotNfc,
    /// The text holds a NUL or a leading Byte Order Mark, or is longer than the name's bound.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// A UTF-8 name of at most `N` bytes with no NUL, held inline.
///
/// A NUL ends a name on the wire (M2-104 §7.1.4: unused bytes of the last
/// packet are `0x00`), so a name cannot contain one. [`EndpointName`] and
/// [`BlockName`] are the two sizes.
///
/// M2-104 §1.8 (Unicode in Message Fields) has MIDI messages carry only
/// NFC-normalized UTF-8 text, with no Byte Order Mark. A name is held as given
/// and never composed here: [`new`](Self::new) and [`FromStr`] refuse text that
/// is not in NFC ([`NameError::NotNfc`]) and a leading BOM, so a name read from
/// a peer that sent loosely spelled text is refused and a caller that wants it
/// composes the text first. The length bound is on the bytes.
///
/// With the `serde` feature it is its text, read back through [`FromStr`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "String", into = "String"))]
pub struct Name<const N: usize>(BoundedText<0, N>);

/// The bytes of an Endpoint Name (M2-104 §7.1.4), which is also the capacity
/// of the assembler that reads one.
pub const ENDPOINT_NAME_BYTES: usize = 98;

/// The bytes of a Function Block Name (M2-104 §7.1.9).
pub const BLOCK_NAME_BYTES: usize = 91;

/// The bytes of a Product Instance Id (M2-104 §7.1.5).
pub const INSTANCE_ID_BYTES: usize = 42;

/// An Endpoint Name: at most 98 bytes, a Start, five Continue and an End
/// packet of 14 bytes (M2-104 §7.1.4).
pub type EndpointName = Name<ENDPOINT_NAME_BYTES>;

/// A Function Block Name: at most 91 bytes.
///
/// M2-104 §7.1.9 bounds the name at 91 bytes, whether it is one Complete
/// message or a Start, up to five Continue messages and an End. A Function
/// Block Name packet carries 13 bytes, and 7 x 13 = 91, one less than an
/// Endpoint Name's 98 (7 x 14).
pub type BlockName = Name<BLOCK_NAME_BYTES>;

impl<const N: usize> Name<N> {
    /// The empty name: a Function Block with no name is still answered with one (M2-104
    /// §7.1.9: "one Function Block Name Notification message per Function Block"), and an
    /// empty text is one `Complete` packet of zeros.
    pub const EMPTY: Self = Self(BoundedText::of(""));

    /// The name, or `None` when the text is longer than `N` bytes, holds a NUL,
    /// starts with a Byte Order Mark or is not in NFC (§1.8). [`FromStr`] says
    /// which.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        Self::parse(text).ok()
    }

    /// The name for display: `text` composed to NFC (§1.8), and cut at the last character
    /// boundary within `N` bytes when it is longer. The cut is lossy text for a reader to
    /// show, never an identity: two longer names that share a prefix share this name. A name
    /// a user typed or a peer sent goes through [`new`](Self::new), which refuses a longer
    /// one and text that is not composed.
    ///
    /// `None` for a leading Byte Order Mark or a NUL anywhere in the text, the cut-off tail
    /// included, which no name holds; never for length.
    ///
    /// ```
    /// use tutti_ump::stream::BlockName;
    ///
    /// let name = BlockName::truncated(&"a".repeat(200)).unwrap();
    /// assert_eq!(name.as_str(), "a".repeat(91));
    /// assert_eq!(BlockName::truncated("a\0"), None);
    /// ```
    #[must_use]
    pub fn truncated(text: &str) -> Option<Self> {
        let composed: Cow<'_, str> = if is_nfc(text) {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(text.nfc().collect::<String>())
        };
        let mut end = composed.len().min(N);
        while !composed.is_char_boundary(end) {
            end -= 1;
        }
        if composed.contains('\0') || composed.starts_with('\u{FEFF}') {
            return None;
        }
        Self::new(&composed[..end])
    }

    /// The name a Stream message's `bytes` hold, or `None` for bytes that are
    /// not UTF-8 or that [`new`](Self::new) refuses.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        Self::new(core::str::from_utf8(bytes).ok()?)
    }

    /// The name, or why the text is not one.
    ///
    /// # Errors
    ///
    /// [`BoundedTextError::Bom`] for a leading Byte Order Mark, [`BoundedTextError::Nul`] for
    /// a NUL, [`BoundedTextError::TooLong`] when the text is longer than `N` bytes (each as
    /// [`NameError::Text`]), and [`NameError::NotNfc`] for text that is not in NFC.
    fn parse(text: &str) -> Result<Self, NameError> {
        let held = text.parse().map(Self)?;
        if is_nfc(text) {
            Ok(held)
        } else {
            Err(NameError::NotNfc)
        }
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

impl<const N: usize> AsRef<str> for Name<N> {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl<const N: usize> TryFrom<String> for Name<N> {
    type Error = NameError;

    fn try_from(text: String) -> Result<Self, NameError> {
        Self::parse(&text)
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
        Self::parse(text)
    }
}

/// A Product Instance Id: ASCII `32..=126`, at most 42 bytes, a Start, one
/// Continue and an End packet of 14 bytes (M2-104 §7.1.5). It may be empty.
///
/// With the `serde` feature it is its text, read back through
/// [`FromStr`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "String", into = "String"))]
pub struct ProductInstanceId(BoundedText<0, INSTANCE_ID_BYTES>);

impl From<ProductInstanceId> for String {
    fn from(id: ProductInstanceId) -> Self {
        id.as_str().to_owned()
    }
}

impl TryFrom<String> for ProductInstanceId {
    type Error = InstanceIdError;

    fn try_from(text: String) -> Result<Self, InstanceIdError> {
        Self::parse(&text)
    }
}

impl ProductInstanceId {
    /// The Id, or `None` when it is longer than 42 bytes or holds a byte
    /// outside `32..=126`. [`FromStr`] says which.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        Self::parse(text).ok()
    }

    /// The Id, or why the text is not one.
    ///
    /// # Errors
    ///
    /// [`InstanceIdError::NotPrintableAscii`] for any byte outside `32..=126`
    /// (a NUL included), [`InstanceIdError::Text`] past 42 bytes.
    fn parse(text: &str) -> Result<Self, InstanceIdError> {
        if !text.bytes().all(|b| (32..=126).contains(&b)) {
            return Err(InstanceIdError::NotPrintableAscii);
        }
        Ok(text.parse().map(Self)?)
    }

    /// The Id a Stream message's `bytes` hold, or `None` for bytes that are
    /// not UTF-8, longer than 42 or outside `32..=126`.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        Self::parse(core::str::from_utf8(bytes).ok()?).ok()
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

impl AsRef<str> for ProductInstanceId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl FromStr for ProductInstanceId {
    type Err = InstanceIdError;

    fn from_str(text: &str) -> Result<Self, InstanceIdError> {
        Self::parse(text)
    }
}

#[cfg(test)]
mod tests;
