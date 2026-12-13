//! What a Client can prove ([`Credentials`]) and what a Host demands
//! ([`Admission`]).

use std::fmt;
use std::sync::Arc;

use crate::{AuthMethods, Username};

/// The secrets a Client answers a challenge with.
///
/// A Client that holds none cannot answer one, and advertises no
/// authentication method in its Invitation.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::{AuthMethods, Credentials};
///
/// let credentials = Credentials::none().secret("1234");
/// assert_eq!(credentials.methods(), AuthMethods::SHARED_SECRET);
/// ```
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Credentials {
    pub(crate) secret: Option<String>,
    pub(crate) user: Option<(Username, String)>,
}

impl Credentials {
    /// Creates credentials that hold no secret.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Sets the shared secret, such as a 4-digit code, used to answer a challenge.
    #[must_use]
    pub fn secret(mut self, secret: impl Into<String>) -> Self {
        self.secret = Some(secret.into());
        self
    }

    /// Sets the user name and password used to answer a user authentication challenge.
    #[must_use]
    pub fn user(mut self, username: Username, password: impl Into<String>) -> Self {
        self.user = Some((username, password.into()));
        self
    }

    /// The methods these credentials can answer.
    #[must_use]
    pub fn methods(&self) -> AuthMethods {
        let secret = if self.secret.is_some() {
            AuthMethods::SHARED_SECRET
        } else {
            AuthMethods::empty()
        };
        let user = if self.user.is_some() {
            AuthMethods::USER
        } else {
            AuthMethods::empty()
        };
        secret | user
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("methods", &self.methods())
            .finish_non_exhaustive()
    }
}

/// How a Host decides whether an Invitation becomes a Session: it accepts every one, asks you, or
/// checks a password.
#[derive(Clone, PartialEq, Eq)]
pub enum Admission {
    /// Every Invitation is accepted.
    Open,
    /// The application decides for each Invitation: the Host tells the Client to wait and
    /// reports an [`Event::Confirm`](crate::Event::Confirm). Answer with
    /// [`Host::accept`](crate::Host::accept) or [`Host::decline`](crate::Host::decline).
    Confirm,
    /// A Client must answer a challenge with this shared secret.
    SharedSecret(Arc<str>),
    /// A Client must answer a challenge with the password of one of these
    /// users.
    Users(Arc<[(Username, String)]>),
}

impl fmt::Debug for Admission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open => f.write_str("Open"),
            Self::Confirm => f.write_str("Confirm"),
            Self::SharedSecret(_) => f.write_str("SharedSecret(..)"),
            Self::Users(users) => write!(f, "Users({} users)", users.len()),
        }
    }
}
