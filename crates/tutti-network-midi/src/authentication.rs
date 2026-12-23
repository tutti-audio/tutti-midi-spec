//! Authenticating an Invitation (M2-124 sections 6.7 to 6.10, "Invitation Reply: Authentication
//! Required" to "Invitation with User Authentication").
//!
//! A Host that wants a Client to authenticate issues a [`CryptoNonce`] (section 6.7); the Client
//! answers with the SHA-256 digest of the CryptoNonce and its secret (section 6.9) or, for user
//! authentication, of the CryptoNonce, its [`Username`] and its password (section 6.10). A Client holds
//! [`Credentials`] to answer with; a Host's [`Admission`] says what it demands. The
//! [`State`] of an Invitation Reply says why a Host asks again (Tables 15 and 17).

use alloc::string::String;
use alloc::sync::Arc;
use core::fmt;

use sha2::{Digest as _, Sha256};
use tutti_midi_derive::WireEnum;
use tutti_ump::unicode::BoundedText;

use crate::invitation::Capabilities;

/// The first printable ASCII character, the space.
const PRINTABLE_FIRST: u8 = 32;
/// The printable ASCII characters, `32..=126`.
const PRINTABLE_COUNT: u8 = 95;
/// The random bytes below this map onto the printable characters evenly: twice
/// [`PRINTABLE_COUNT`].
const UNBIASED_BELOW: u8 = 2 * PRINTABLE_COUNT;

/// A CryptoNonce (M2-124 section 1.4.1, "Definitions", and section 6.7, "Invitation Reply:
/// Authentication Required"): 16 bytes of printable ASCII (`32..=126`) a Host issues to a Client
/// that must authenticate.
///
/// A Client hashes it with its secret, so a digest from an earlier session
/// does not authenticate a new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CryptoNonce([u8; 16]);

impl CryptoNonce {
    /// The digest of this CryptoNonce followed by a shared secret (M2-124 section 6.9).
    #[must_use]
    pub(crate) fn secret_digest(&self, secret: &str) -> Digest {
        Digest::hash(&[&self.0, secret.as_bytes()])
    }

    /// The digest of this CryptoNonce, the username and the password, in that order (M2-124
    /// section 6.10).
    #[must_use]
    pub(crate) fn user_digest(&self, username: &Username, password: &str) -> Digest {
        Digest::hash(&[&self.0, username.as_str().as_bytes(), password.as_bytes()])
    }

    /// Creates a CryptoNonce from 16 bytes. Returns `None` unless every byte is printable ASCII (32
    /// to 126), as M2-124 section 6.7 requires of a sender.
    #[must_use]
    pub fn new(bytes: [u8; 16]) -> Option<Self> {
        bytes
            .iter()
            .all(|b| (PRINTABLE_FIRST..PRINTABLE_FIRST + PRINTABLE_COUNT).contains(b))
            .then_some(Self(bytes))
    }

    /// A CryptoNonce a peer sent, any ASCII bytes, or `None` for a byte past ASCII. The range is a
    /// requirement on the sender; the Client answers with the digest of the bytes it was given.
    pub(crate) fn from_wire(bytes: [u8; 16]) -> Option<Self> {
        bytes.is_ascii().then_some(Self(bytes))
    }

    /// Creates a CryptoNonce (M2-124 section 6.7) from random bytes, by calling `next_block` for 16 random bytes at a time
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
    /// use tutti_network_midi::authentication::CryptoNonce;
    ///
    /// let nonce = CryptoNonce::from_random_blocks(|| Ok::<_, Infallible>([7u8; 16])).unwrap();
    /// assert!(nonce.get().iter().all(|b| (32..=126).contains(b)));
    /// ```
    pub fn from_random_blocks<E>(
        mut next_block: impl FnMut() -> Result<[u8; 16], E>,
    ) -> Result<Self, E> {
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

    /// Returns the 16 bytes of the CryptoNonce (M2-124 section 6.7, Table 14, "Invitation Reply:
    /// Authentication Required" payload).
    #[must_use]
    pub const fn get(&self) -> [u8; 16] {
        self.0
    }
}

/// The error returned when a [`CryptoNonceSource`] has no random bytes to give for the
/// CryptoNonce of an Invitation Reply: Authentication Required (M2-124 section 6.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no random bytes are available for a CryptoNonce")]
pub struct CryptoNonceError;

/// A supplier of the CryptoNonces a [`Host`](crate::Host) sends to a Client that must
/// authenticate (M2-124 sections 6.7 and 6.8, "Invitation Reply: Authentication Required" and
/// "User Authentication Required"). A plain function `fn() -> Result<CryptoNonce, CryptoNonceError>` is a `CryptoNonceSource`; make a
/// [`CryptoNonce`] from random bytes with [`CryptoNonce::from_random_blocks`].
///
/// A Host shares one source among its sessions, so it takes `&self`; a source that keeps state
/// holds it behind interior mutability.
pub trait CryptoNonceSource: core::fmt::Debug + Send + Sync {
    /// Returns a CryptoNonce for an Invitation.
    ///
    /// # Errors
    ///
    /// [`CryptoNonceError`] when there are no random bytes to give.
    fn nonce(&self) -> Result<CryptoNonce, CryptoNonceError>;
}

impl CryptoNonceSource for fn() -> Result<CryptoNonce, CryptoNonceError> {
    fn nonce(&self) -> Result<CryptoNonce, CryptoNonceError> {
        self()
    }
}

/// A username for an Invitation with User Authentication (M2-124 section 6.10, Table 19): 1
/// to 988 bytes, the payload that is left beside the 32-byte digest.
///
/// The name is not changed in any way (it is not Unicode-normalised), because the digest is
/// calculated over the exact bytes.
pub type Username = BoundedText<1, 988>;

/// The Authentication State of an Invitation Reply: Authentication Required, which says why a
/// Host asks for the shared secret (M2-124 section 6.7, Table 15 "Values for Authentication
/// State").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum SecretState {
    /// 0x00, "First authentication request": the first request for authentication, in answer to an Invitation.
    #[wire(0x00)]
    FirstAuthenticationRequest,
    /// 0x01, "Previously provided Authentication Digest is not correct": the digest in the last
    /// Invitation with Authentication was wrong.
    #[wire(0x01)]
    DigestNotCorrect,
}

/// The Authentication State of an Invitation Reply: User Authentication Required, which says
/// why a Host asks for a username and password (M2-124 section 6.8, Table 17 "Values for
/// Invitation Reply: User Authentication Required").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum UserState {
    /// 0x00, "First authentication request": the first request for authentication, in answer to an Invitation.
    #[wire(0x00)]
    FirstAuthenticationRequest,
    /// 0x01, "Previously provided Authentication Digest is not correct": the digest in the last
    /// Invitation with User Authentication was wrong.
    #[wire(0x01)]
    DigestNotCorrect,
    /// 0x02, "Previously provided username is not found": the username in the last Invitation
    /// with User Authentication is not one the Host knows.
    #[wire(0x02)]
    UsernameNotFound,
}

/// The Authentication State a Host's Invitation Reply carries, from the table of its method:
/// Table 15 for the shared secret (section 6.7), Table 17 for user authentication (section 6.8).
/// Only Table 17 has "username is not found".
///
/// [`Event::AuthenticationFailed`](crate::Event::AuthenticationFailed) carries the state of the
/// reply that refused a Client's digest or username.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    /// A state of Table 15.
    Secret(SecretState),
    /// A state of Table 17.
    User(UserState),
}

/// The secrets a Client answers an Invitation Reply: Authentication Required with (M2-124
/// sections 6.9 and 6.10).
///
/// A Client that holds none cannot answer one, and advertises no
/// authentication capability in its Invitation.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::authentication::Credentials;
/// use tutti_network_midi::invitation::Capabilities;
///
/// let credentials = Credentials::default().secret("1234");
/// assert_eq!(credentials.capabilities(), Capabilities::AUTHENTICATION);
/// ```
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Credentials {
    pub(crate) secret: Option<String>,
    pub(crate) user: Option<(Username, String)>,
}

impl Credentials {
    /// Sets the shared secret, such as a 4-digit code, used to answer an Invitation Reply:
    /// Authentication Required (M2-124 section 6.9).
    #[must_use]
    pub fn secret(mut self, secret: impl Into<String>) -> Self {
        self.secret = Some(secret.into());
        self
    }

    /// Sets the username and password used to answer an Invitation Reply: User Authentication
    /// Required (M2-124 section 6.10).
    #[must_use]
    pub fn user(mut self, username: Username, password: impl Into<String>) -> Self {
        self.user = Some((username, password.into()));
        self
    }

    /// The Invitation capabilities these credentials can answer (M2-124 Table 11).
    #[must_use]
    pub fn capabilities(&self) -> Capabilities {
        let secret = if self.secret.is_some() {
            Capabilities::AUTHENTICATION
        } else {
            Capabilities::empty()
        };
        let user = if self.user.is_some() {
            Capabilities::USER_AUTHENTICATION
        } else {
            Capabilities::empty()
        };
        secret | user
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("capabilities", &self.capabilities())
            .finish_non_exhaustive()
    }
}

/// How a Host decides whether an Invitation becomes a Session (M2-124 section 6.4, "Invitation":
/// the Host accepts, or falls back to asking the user, and sections 6.9 and 6.10 for the
/// authenticated Invitations): it accepts every one, asks the application, or checks a secret or
/// a user's password.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Admission {
    /// Every Invitation is accepted (Invitation Reply: Accepted, section 6.5).
    Open,
    /// The application decides for each Invitation: the Host tells the Client to wait (Invitation
    /// Reply: Pending, section 6.6) and reports an
    /// [`Event::Invitation`](crate::Event::Invitation). Answer with
    /// [`Host::accept`](crate::Host::accept) or [`Host::reject`](crate::Host::reject).
    Invitation,
    /// A Client must answer an Invitation Reply: Authentication Required with this shared
    /// secret (section 6.9).
    SharedSecret(Arc<str>),
    /// A Client must answer an Invitation Reply: User Authentication Required with the password
    /// of one of these users (section 6.10).
    Users(Arc<[(Username, String)]>),
}

impl fmt::Debug for Admission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open => f.write_str("Open"),
            Self::Invitation => f.write_str("Invitation"),
            Self::SharedSecret(_) => f.write_str("SharedSecret(..)"),
            Self::Users(users) => write!(f, "Users({} users)", users.len()),
        }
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
        let nonce = CryptoNonce::from_random_blocks(|| next.next().copied().ok_or(())).unwrap();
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
        let result = CryptoNonce::from_random_blocks(|| {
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
