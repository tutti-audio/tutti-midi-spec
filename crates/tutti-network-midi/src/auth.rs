//! The authentication values of an Invitation (M2-124 sections 6.7 to 6.10):
//! the [`Nonce`] a Host issues and the [`Digest`] a Client answers with.

use sha2::{Digest as _, Sha256};

use crate::Username;

/// The first printable ASCII character, the space.
const PRINTABLE_FIRST: u8 = 32;
/// The printable ASCII characters, `32..=126`.
const PRINTABLE_COUNT: u8 = 95;
/// The random bytes below this map onto the printable characters evenly: twice
/// [`PRINTABLE_COUNT`].
const UNBIASED_BELOW: u8 = 2 * PRINTABLE_COUNT;

/// The 16 bytes of printable ASCII (`32..=126`) a Host issues to a Client that
/// must authenticate (M2-124 section 6.7).
///
/// A Client hashes it with its secret, so a digest from an earlier session
/// does not authenticate a new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Nonce([u8; 16]);

impl Nonce {
    /// The digest of this nonce followed by a shared secret (M2-124 section 6.9).
    #[must_use]
    pub(crate) fn secret_digest(&self, secret: &str) -> Digest {
        Digest::hash(&[&self.0, secret.as_bytes()])
    }

    /// The digest of this nonce, the user name and the password, in that order (M2-124
    /// section 6.10).
    #[must_use]
    pub(crate) fn user_digest(&self, username: &Username, password: &str) -> Digest {
        Digest::hash(&[&self.0, username.as_str().as_bytes(), password.as_bytes()])
    }

    /// Creates a nonce from 16 bytes. Returns `None` unless every byte is printable ASCII (32
    /// to 126), as M2-124 section 6.7 requires of a sender.
    #[must_use]
    pub fn new(bytes: [u8; 16]) -> Option<Self> {
        bytes
            .iter()
            .all(|b| (PRINTABLE_FIRST..PRINTABLE_FIRST + PRINTABLE_COUNT).contains(b))
            .then_some(Self(bytes))
    }

    /// A nonce a peer sent, any ASCII bytes, or `None` for a byte past ASCII. The range is a
    /// requirement on the sender; the Client answers with the digest of the bytes it was given.
    pub(crate) fn received(bytes: [u8; 16]) -> Option<Self> {
        bytes.is_ascii().then_some(Self(bytes))
    }

    /// Creates a nonce from random bytes, by calling `next_block` for 16 random bytes at a time
    /// until it has 16 printable characters.
    ///
    /// # Errors
    ///
    /// Returns the error of `next_block`, which ends the draw.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::convert::Infallible;
    /// use tutti_network_midi::Nonce;
    ///
    /// let nonce = Nonce::draw(|| Ok::<_, Infallible>([7u8; 16])).unwrap();
    /// assert!(nonce.get().iter().all(|b| (32..=126).contains(b)));
    /// ```
    pub fn draw<E>(mut next_block: impl FnMut() -> Result<[u8; 16], E>) -> Result<Self, E> {
        // A byte below 190 picks the character `b % 95` above the space; 190 is two whole turns
        // of 95, so the 95 characters are equally likely (a modulo over all 256 values would
        // favour the first 66). Every other byte is skipped.
        let mut nonce = [0u8; 16];
        let mut filled = 0;
        while filled < nonce.len() {
            for byte in next_block()? {
                if byte < UNBIASED_BELOW && filled < nonce.len() {
                    nonce[filled] = PRINTABLE_FIRST + byte % PRINTABLE_COUNT;
                    filled += 1;
                }
            }
        }
        Ok(Self(nonce))
    }

    /// Returns the 16 bytes of the nonce.
    #[must_use]
    pub const fn get(&self) -> [u8; 16] {
        self.0
    }
}

/// The error returned when a [`NonceSource`] has no random bytes to give.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no random bytes are available for a nonce")]
pub struct NonceError;

/// A supplier of the nonces (random challenges) a [`Host`](crate::Host) sends to a Client that must
/// authenticate. A plain function `fn() -> Result<Nonce, NonceError>` is a `NonceSource`; make a
/// [`Nonce`] from random bytes with [`Nonce::draw`].
///
/// A Host shares one source among its sessions, so it takes `&self`; a source that keeps state
/// holds it behind interior mutability.
pub trait NonceSource: std::fmt::Debug + Send + Sync {
    /// Returns a nonce for an Invitation.
    ///
    /// # Errors
    ///
    /// [`NonceError`] when there are no random bytes to give.
    fn nonce(&self) -> Result<Nonce, NonceError>;
}

impl NonceSource for fn() -> Result<Nonce, NonceError> {
    fn nonce(&self) -> Result<Nonce, NonceError> {
        self()
    }
}

/// A SHA-256 authentication digest (M2-124 sections 6.9 and 6.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Digest([u8; 32]);

impl Digest {
    /// A digest from its 32 bytes.
    #[must_use]
    pub(crate) const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The 32 bytes.
    #[must_use]
    pub(crate) const fn get(&self) -> [u8; 32] {
        self.0
    }

    /// Whether the digests are equal, comparing every byte whatever the
    /// first difference, so the time taken does not say how much matched.
    #[must_use]
    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.0
            .iter()
            .zip(&other.0)
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
    }

    fn hash(parts: &[&[u8]]) -> Self {
        let mut hasher = Sha256::new();
        for part in parts {
            hasher.update(part);
        }
        Self(hasher.finalize().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawn_nonce_skips_the_bytes_that_would_bias_it() {
        // 190 is two turns of 95: bytes from 190 up are skipped, the rest map
        // to `32 + b % 95`.
        let blocks = [
            [
                0, 94, 95, 189, 190, 191, 255, 254, 100, 101, 102, 103, 104, 105, 106, 107,
            ],
            [
                255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 1, 2, 3, 4,
            ],
        ];
        let mut next = blocks.iter();
        let nonce = Nonce::draw(|| next.next().copied().ok_or(())).unwrap();
        assert_eq!(
            nonce.get(),
            [
                32, 126, 32, 126, 37, 38, 39, 40, 41, 42, 43, 44, 33, 34, 35, 36
            ]
        );
    }

    #[test]
    fn a_draw_that_runs_out_of_entropy_fails_with_its_error() {
        let mut blocks = 0;
        let result = Nonce::draw(|| {
            blocks += 1;
            if blocks == 1 {
                Ok([255; 16])
            } else {
                Err("dry")
            }
        });
        assert_eq!(result, Err("dry"));
    }
}
