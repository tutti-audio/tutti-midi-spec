//! The UTF-8 strings a command carries outside the endpoint names:
//! [`ByeText`] and [`NakText`] (a Bye's and a NAK's message, an [`AdvisoryText`])
//! and [`Username`]. Each holds a [`tutti_ump::unicode::BoundedText`], whose bounds are in
//! bytes.

use std::num::NonZeroUsize;

use core::fmt;
use core::str::FromStr;

use tutti_ump::unicode::BoundedText;
use tutti_ump::unicode::BoundedTextError;

/// A Bye message: up to 1020 bytes, the most a Bye's payload of 255 words
/// holds (M2-124 Table 26). A string ends at the first NUL or at the end of
/// the command (M2-124 section 5.3), so a NUL cannot be part of one.
pub(crate) type ByeText = AdvisoryText<1020>;

/// A NAK message: up to 1016 bytes, the most 255 payload words hold beside the
/// refused command's header word (M2-124 Table 24).
pub(crate) type NakText = AdvisoryText<1016>;

/// A user name for an Invitation with User Authentication: 1 to 988 bytes, the
/// payload that is left beside the 32-byte digest.
///
/// It is held exactly as given and never NFC-normalised: the digest hashes the
/// peer's bytes, so a normalised name would hash differently from the one the
/// peer sent.
pub type Username = BoundedText<1, 988>;

/// The message of a Bye or a NAK (M2-124 Tables 24 and 26): up to `MAX` bytes of
/// UTF-8 for the user, and how many bytes of the text a peer sent were not read.
///
/// A message is advisory: it changes nothing the session does, so a receiver
/// keeps what it can read. Text a peer sent that is not UTF-8 is read up to the
/// last whole character before the bad byte, and [`cut`](Self::cut) counts the
/// bytes after it. A message built here is whole.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct AdvisoryText<const MAX: usize> {
    text: BoundedText<0, MAX>,
    cut: Option<NonZeroUsize>,
}

impl<const MAX: usize> AdvisoryText<MAX> {
    /// The whole message `text`, or `None` when it is longer than `MAX` bytes or
    /// holds a NUL.
    #[must_use]
    #[cfg(test)]
    pub(crate) fn new(text: &str) -> Option<Self> {
        Some(Self {
            text: BoundedText::new(text).ok()?,
            cut: None,
        })
    }

    /// The message a peer sent: `text` is what was read and `cut` the bytes of
    /// the field that were not.
    pub(crate) fn read(text: BoundedText<0, MAX>, cut: usize) -> Self {
        Self {
            text,
            cut: NonZeroUsize::new(cut),
        }
    }

    /// The message.
    #[must_use]
    pub(crate) fn as_str(&self) -> &str {
        self.text.as_str()
    }

    /// How many bytes of the message a peer sent were not read, or `None` when
    /// it is whole.
    #[must_use]
    pub(crate) const fn cut(&self) -> Option<NonZeroUsize> {
        self.cut
    }
}

impl<const MAX: usize> TryFrom<&str> for AdvisoryText<MAX> {
    type Error = BoundedTextError;

    /// The whole message `text`, or why it is not one: longer than `MAX` bytes, or holding a NUL
    /// (which ends a string on the wire).
    fn try_from(text: &str) -> Result<Self, BoundedTextError> {
        Ok(Self {
            text: text.parse()?,
            cut: None,
        })
    }
}

impl<const MAX: usize> FromStr for AdvisoryText<MAX> {
    type Err = BoundedTextError;

    fn from_str(text: &str) -> Result<Self, BoundedTextError> {
        Self::try_from(text)
    }
}

impl<const MAX: usize> fmt::Display for AdvisoryText<MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
