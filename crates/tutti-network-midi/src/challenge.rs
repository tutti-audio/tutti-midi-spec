//! What a Host's [`Admission`](crate::Admission) asks of a Client, and how it
//! judges the answer.

use std::fmt;
use std::sync::Arc;

use crate::{
    AuthChallenge, AuthMethods, AuthState, ByeReason, Command, Digest, EndpointIdentity, Nonce,
    UserAuthChallenge, UserAuthState, UserAuthentication, Username,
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
    SharedSecret(AuthState),
    User(UserAuthState),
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
            Self::User(UserAuthState::UserNotFound) => ByeReason::UsernameNotFound,
            Self::SharedSecret(_) | Self::User(_) => ByeReason::AuthenticationFailed,
        }
    }
}

/// What a Host concludes from an answer to its challenge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The digest is right.
    Right,
    /// The answer failed, and the state the Host challenges again with says why.
    Wrong(State),
    /// The answer is of a method the challenge did not ask for.
    NotAsked,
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
            Self::SharedSecret(_) => State::SharedSecret(AuthState::First),
            Self::Users(_) => State::User(UserAuthState::First),
        }
    }

    /// The verdict on a Client's `answer` to this challenge.
    pub(crate) fn judge(&self, nonce: &Nonce, answer: Answer<'_>) -> Verdict {
        match (self, answer) {
            (Self::SharedSecret(secret), Answer::Secret(digest)) => verdict(
                &Digest::of_secret(nonce, secret),
                digest,
                State::SharedSecret(AuthState::DigestWrong),
            ),
            (Self::Users(users), Answer::User(answer)) => users
                .iter()
                .find(|(name, _)| name == &answer.username)
                .map_or(
                    Verdict::Wrong(State::User(UserAuthState::UserNotFound)),
                    |(name, password)| {
                        verdict(
                            &Digest::of_user(nonce, name, password),
                            &answer.digest,
                            State::User(UserAuthState::DigestWrong),
                        )
                    },
                ),
            (Self::SharedSecret(_), Answer::User(_)) | (Self::Users(_), Answer::Secret(_)) => {
                Verdict::NotAsked
            }
        }
    }
}

/// What a Client answered a challenge with.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Answer<'a> {
    /// An Invitation with Authentication.
    Secret(&'a Digest),
    /// An Invitation with User Authentication.
    User(&'a UserAuthentication),
}

/// Right when the digest is the one the Host computes, else wrong with `wrong`.
fn verdict(expected: &Digest, got: &Digest, wrong: State) -> Verdict {
    if expected.matches(got) {
        Verdict::Right
    } else {
        Verdict::Wrong(wrong)
    }
}
