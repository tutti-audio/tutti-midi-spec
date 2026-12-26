//! What a Host's [`Admission`](crate::authentication::Admission) asks of a Client, and how it
//! authenticates the Invitation that follows.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use core::fmt;

use crate::authentication::{CryptoNonce, Digest, SecretState, State, UserState, Username};
use crate::invitation::Capabilities;
use crate::login_guard::Account;
use crate::{AuthChallenge, Command, EndpointIdentity, UserAuthChallenge, UserAuthentication, bye};

/// The secrets an [`Admission`](crate::authentication::Admission) that challenges holds: a
/// shared handle, cloned once when a Host enters the challenged state.
#[derive(Clone)]
pub(crate) enum Challenge {
    SharedSecret(Arc<str>),
    Users(Arc<[(Username, String)]>),
}

impl fmt::Debug for Challenge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SharedSecret(_) => "SharedSecret(..)",
            Self::Users(_) => "Users(..)",
        })
    }
}

impl State {
    /// The Invitation Reply that carries this state.
    pub(crate) fn command(self, nonce: CryptoNonce, identity: EndpointIdentity) -> Command {
        match self {
            Self::Secret(state) => {
                Command::InvitationReplyAuthenticationRequired(Box::new(AuthChallenge {
                    state: state.into(),
                    nonce,
                    identity,
                }))
            }
            Self::User(state) => {
                Command::InvitationReplyUserAuthenticationRequired(Box::new(UserAuthChallenge {
                    state: state.into(),
                    nonce,
                    identity,
                }))
            }
        }
    }

    /// The Bye Reason that ends the session when a failure with this state is the last one
    /// allowed (M2-124 Table 30).
    pub(crate) fn bye_reason(self) -> bye::Reason {
        match self {
            Self::User(UserState::UsernameNotFound) => bye::Reason::UsernameNotFound,
            Self::Secret(_) | Self::User(_) => bye::Reason::AuthenticationFailed,
        }
    }
}

/// Whether a Host authenticates an Invitation with Authentication or with User Authentication
/// (M2-124 sections 6.7 to 6.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Authentication {
    /// The Authentication Digest is the one the Host computes.
    Authenticated,
    /// The Host fails to authenticate the Invitation, and challenges again with this state.
    Failed(State),
    /// The Invitation is of the other method: Command not Expected (section 6.15).
    NotExpected,
}

impl Challenge {
    /// The method a Client must advertise to be challenged.
    pub(crate) fn required(&self) -> Capabilities {
        match self {
            Self::SharedSecret(_) => Capabilities::AUTHENTICATION,
            Self::Users(_) => Capabilities::USER_AUTHENTICATION,
        }
    }

    /// The state of the first challenge, in answer to an Invitation.
    pub(crate) fn first(&self) -> State {
        match self {
            Self::SharedSecret(_) => State::Secret(SecretState::FirstAuthenticationRequest),
            Self::Users(_) => State::User(UserState::FirstAuthenticationRequest),
        }
    }

    /// The account an `invitation` tries: the user's place in the list, 0 for the shared
    /// secret, `None` for a username the list does not have.
    pub(crate) fn account(&self, invitation: AuthInvitation<'_>) -> Account {
        match (self, invitation) {
            (Self::Users(users), AuthInvitation::WithUserAuth(invitation)) => users
                .iter()
                .position(|(name, _)| name == &invitation.username),
            _ => Some(0),
        }
    }

    /// Authenticates a Client's `invitation` against this challenge.
    pub(crate) fn authenticate(
        &self,
        nonce: &CryptoNonce,
        invitation: AuthInvitation<'_>,
    ) -> Authentication {
        match (self, invitation) {
            (Self::SharedSecret(secret), AuthInvitation::WithAuth(digest)) => compare(
                &nonce.secret_digest(secret),
                digest,
                State::Secret(SecretState::DigestNotCorrect),
            ),
            (Self::Users(users), AuthInvitation::WithUserAuth(invitation)) => users
                .iter()
                .find(|(name, _)| name == &invitation.username)
                .map_or(
                    Authentication::Failed(State::User(UserState::UsernameNotFound)),
                    |(name, password)| {
                        compare(
                            &nonce.user_digest(name, password),
                            &invitation.digest,
                            State::User(UserState::DigestNotCorrect),
                        )
                    },
                ),
            (Self::SharedSecret(_), AuthInvitation::WithUserAuth(_))
            | (Self::Users(_), AuthInvitation::WithAuth(_)) => Authentication::NotExpected,
        }
    }
}

/// The Invitation a Client sends to a challenge: with Authentication (M2-124 section 6.9) or
/// with User Authentication (section 6.10).
#[derive(Clone, Copy, Debug)]
pub(crate) enum AuthInvitation<'a> {
    /// An Invitation with Authentication.
    WithAuth(&'a Digest),
    /// An Invitation with User Authentication.
    WithUserAuth(&'a UserAuthentication),
}

/// Authenticated when the digest is the one the Host computes, else failed with `failed`.
fn compare(expected: &Digest, got: &Digest, failed: State) -> Authentication {
    if expected.matches(got) {
        Authentication::Authenticated
    } else {
        Authentication::Failed(failed)
    }
}
