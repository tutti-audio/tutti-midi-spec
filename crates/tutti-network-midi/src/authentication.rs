//! Checking a Client's password before connecting (M2-124 sections 6.7 to 6.10).
//!
//! A Host that wants this sends a random string, a [`CryptoNonce`] (section 6.7). The Client
//! answers with a SHA-256 *digest*, a fingerprint, of that string and its secret (section 6.9). For
//! a username and password it covers the string, the [`Username`] and the password (section 6.10).
//! The password itself never crosses the network.
//!
//! A short secret is easy to find for someone who can see the traffic: read
//! [what a login protects against](crate#what-a-login-protects-against) before you choose one.
//!
//! A Client keeps its [`Credentials`], and a Host's [`Admission`] says what it asks for; both
//! hold each secret as a [`Secret`], which does not print itself. The
//! [`State`] in a Host's reply says why it asks again (Tables 15 and 17).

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

/// A random string of 16 printable characters that a Host sends so that a password can be checked
/// (M2-124 sections 1.4.1 and 6.7).
///
/// The Client mixes it into its digest, so a digest from an earlier connection does not work again.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::authentication::CryptoNonce;
///
/// assert!(CryptoNonce::new(*b"0123456789abcdef").is_some());
/// assert!(CryptoNonce::new([0; 16]).is_none());
/// ```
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

    /// Creates a CryptoNonce from 16 bytes, or `None` unless all are printable ASCII (32 to 126),
    /// as M2-124 section 6.7 requires of a sender.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::authentication::CryptoNonce;
    ///
    /// let nonce = CryptoNonce::new(*b"0123456789abcdef").unwrap();
    /// assert_eq!(nonce.get(), *b"0123456789abcdef");
    /// ```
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

    /// Creates a CryptoNonce from random bytes.
    ///
    /// It calls `next_block` for 16 random bytes at a time until it has 16 printable characters
    /// (M2-124 section 6.7).
    ///
    /// # Errors
    ///
    /// The error of `next_block`, which ends the draw.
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

    /// Returns the 16 bytes of the CryptoNonce (M2-124 section 6.7, Table 14).
    #[must_use]
    pub const fn get(&self) -> [u8; 16] {
        self.0
    }
}

/// No random bytes are available to make a CryptoNonce (M2-124 section 6.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no random bytes are available for a CryptoNonce")]
pub struct CryptoNonceError;

/// Where a [`Host`](crate::Host) gets the random strings it uses to check passwords (M2-124
/// sections 6.7 and 6.8).
///
/// A plain function `fn() -> Result<CryptoNonce, CryptoNonceError>` is one. Make each
/// [`CryptoNonce`] from real random bytes with [`CryptoNonce::from_random_blocks`].
///
/// A Host shares one source among its connections, so it takes `&self`. A source that changes its
/// own state must use interior mutability, such as a mutex.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::authentication::{CryptoNonce, CryptoNonceError, CryptoNonceSource};
///
/// fn fixed() -> Result<CryptoNonce, CryptoNonceError> {
///     Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap())
/// }
/// let source = fixed as fn() -> Result<CryptoNonce, CryptoNonceError>;
/// assert!(source.nonce().is_ok());
/// ```
pub trait CryptoNonceSource: core::fmt::Debug + Send + Sync {
    /// Returns a CryptoNonce for one invitation.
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

/// A username for logging in (M2-124 section 6.10, Table 19): 1 to 988 bytes.
///
/// The name is not changed in any way, not even Unicode-normalised, because the digest is taken
/// over its exact bytes.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::authentication::Username;
///
/// assert_eq!("ana".parse::<Username>().unwrap().as_str(), "ana");
/// ```
pub type Username = BoundedText<1, 988>;

/// Why a Host asks for the shared secret (M2-124 section 6.7, Table 15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum SecretState {
    /// 0x00: the first request, in answer to an invitation.
    #[wire(0x00)]
    FirstAuthenticationRequest,
    /// 0x01: the digest sent last was wrong.
    #[wire(0x01)]
    DigestNotCorrect,
}

/// Why a Host asks for a username and password (M2-124 section 6.8, Table 17).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum UserState {
    /// 0x00: the first request, in answer to an invitation.
    #[wire(0x00)]
    FirstAuthenticationRequest,
    /// 0x01: the digest sent last was wrong.
    #[wire(0x01)]
    DigestNotCorrect,
    /// 0x02: the Host does not know the username sent last.
    #[wire(0x02)]
    UsernameNotFound,
}

/// Why a Host asks again, from either table.
///
/// Table 15 is for the shared secret (section 6.7), Table 17 for username and password (section
/// 6.8). Only Table 17 has a state for an unknown username.
/// [`Event::AuthenticationFailed`](crate::Event::AuthenticationFailed) carries the state of the
/// reply that refused a Client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    /// A state of Table 15.
    Secret(SecretState),
    /// A state of Table 17.
    User(UserState),
}

/// A shared secret or a password (M2-124 sections 6.9 and 6.10).
///
/// Its `Debug` output is `Secret(..)`, so a secret does not reach a log with the settings that
/// hold it. It has no `Display`; [`as_str`](Self::as_str) gives the text. It is not erased from
/// memory when dropped.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::authentication::Secret;
///
/// let secret = Secret::from("1234");
/// assert_eq!(format!("{secret:?}"), "Secret(..)");
/// assert_eq!(secret.as_str(), "1234");
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Secret(Arc<str>);

impl Secret {
    /// Returns the text of the secret.
    ///
    /// # Examples
    ///
    /// See [`Secret`].
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Secret {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

impl From<String> for Secret {
    fn from(text: String) -> Self {
        Self(text.into())
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// The passwords a Client has to answer a Host with (M2-124 sections 6.9 and 6.10).
///
/// A Client with none cannot answer a request, and its invitation says it can send none. The
/// `Debug` output shows which kinds are set and hides the secrets.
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
    pub(crate) secret: Option<Secret>,
    pub(crate) user: Option<(Username, Secret)>,
}

impl Credentials {
    /// Sets the shared secret, such as a 4-digit code (M2-124 section 6.9).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::authentication::Credentials;
    ///
    /// let credentials = Credentials::default().secret("1234");
    /// assert!(format!("{credentials:?}").find("1234").is_none());
    /// ```
    #[must_use]
    pub fn secret(mut self, secret: impl Into<Secret>) -> Self {
        self.secret = Some(secret.into());
        self
    }

    /// Sets the username and password (M2-124 section 6.10).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::authentication::Credentials;
    /// use tutti_network_midi::invitation::Capabilities;
    ///
    /// let credentials = Credentials::default().user("ana".parse().unwrap(), "secret");
    /// assert_eq!(credentials.capabilities(), Capabilities::USER_AUTHENTICATION);
    /// ```
    #[must_use]
    pub fn user(mut self, username: Username, password: impl Into<Secret>) -> Self {
        self.user = Some((username, password.into()));
        self
    }

    /// Returns which kinds of password these can answer (M2-124 Table 11).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::authentication::Credentials;
    /// use tutti_network_midi::invitation::Capabilities;
    ///
    /// assert_eq!(Credentials::default().capabilities(), Capabilities::empty());
    /// ```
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

/// How a Host decides whether an invitation becomes a connection (M2-124 sections 6.4, 6.9 and
/// 6.10).
///
/// The `Debug` output hides secrets and passwords.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::authentication::Admission;
///
/// let admission = Admission::SharedSecret("1234".into());
/// assert_eq!(format!("{admission:?}"), "SharedSecret(..)");
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Admission {
    /// Every invitation is accepted (section 6.5).
    Open,
    /// You decide on each one.
    ///
    /// The Host tells the Client to wait (section 6.6) and reports an
    /// [`Event::Invitation`](crate::Event::Invitation). Answer with
    /// [`Host::accept`](crate::Host::accept) or [`Host::reject`](crate::Host::reject).
    Invitation,
    /// A Client must know this secret (section 6.9).
    SharedSecret(Secret),
    /// A Client must know the password of one of these users (section 6.10).
    Users(Arc<[(Username, Secret)]>),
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
