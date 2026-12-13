//! What a Host's [`Admission`](crate::Admission) asks of a Client, and how it
//! authenticates the Invitation that follows.

use std::fmt;
use std::sync::Arc;

use crate::{
    AuthChallenge, AuthMethods, AuthenticationState, ByeReason, Command, Digest, EndpointIdentity,
    Nonce, UserAuthChallenge, UserAuthentication, UserAuthenticationState, Username,
};

/// The secrets an [`Admission`](crate::Admission) that challenges holds: a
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

/// The Authentication State a challenge carries, from the table of its method: Table 15 for
/// the shared secret, Table 17 for user authentication (M2-124 sections 6.7 and 6.8). Only
/// Table 17 has User Not Found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    SharedSecret(AuthenticationState),
    User(UserAuthenticationState),
}

impl State {
    /// The Invitation Reply that carries this state.
    pub(crate) fn command(self, nonce: Nonce, identity: EndpointIdentity) -> Command {
        match self {
            Self::SharedSecret(state) => Command::AuthRequired(Box::new(AuthChallenge {
                state: state.into(),
                nonce,
                identity,
            })),
            Self::User(state) => Command::UserAuthRequired(Box::new(UserAuthChallenge {
                state: state.into(),
                nonce,
                identity,
            })),
        }
    }

    /// The Bye Reason that ends the session when a failure with this state is the last one
    /// allowed (M2-124 Table 30).
    pub(crate) fn bye_reason(self) -> ByeReason {
        match self {
            Self::User(UserAuthenticationState::UsernameNotFound) => ByeReason::UsernameNotFound,
            Self::SharedSecret(_) | Self::User(_) => ByeReason::AuthenticationFailed,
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
    pub(crate) fn required(&self) -> AuthMethods {
        match self {
            Self::SharedSecret(_) => AuthMethods::SHARED_SECRET,
            Self::Users(_) => AuthMethods::USER,
        }
    }

    /// The state of the first challenge, in answer to an Invitation.
    pub(crate) fn first(&self) -> State {
        match self {
            Self::SharedSecret(_) => {
                State::SharedSecret(AuthenticationState::FirstAuthenticationRequest)
            }
            Self::Users(_) => State::User(UserAuthenticationState::FirstAuthenticationRequest),
        }
    }

    /// Authenticates a Client's `invitation` against this challenge.
    pub(crate) fn authenticate(
        &self,
        nonce: &Nonce,
        invitation: AuthInvitation<'_>,
    ) -> Authentication {
        match (self, invitation) {
            (Self::SharedSecret(secret), AuthInvitation::WithAuth(digest)) => compare(
                &nonce.secret_digest(secret),
                digest,
                State::SharedSecret(AuthenticationState::DigestNotCorrect),
            ),
            (Self::Users(users), AuthInvitation::WithUserAuth(invitation)) => users
                .iter()
                .find(|(name, _)| name == &invitation.username)
                .map_or(
                    Authentication::Failed(State::User(UserAuthenticationState::UsernameNotFound)),
                    |(name, password)| {
                        compare(
                            &nonce.user_digest(name, password),
                            &invitation.digest,
                            State::User(UserAuthenticationState::DigestNotCorrect),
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
