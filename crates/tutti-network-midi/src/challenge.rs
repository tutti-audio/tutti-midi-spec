//! What a Host's [`Admission`](crate::Admission) asks of a Client, and how it
//! judges the answer.

use std::fmt;
use std::sync::Arc;

use crate::{
    AuthChallenge, AuthMethods, AuthState, Command, Digest, EndpointIdentity, Nonce,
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

/// Why a challenge is issued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Because {
    /// The first challenge, in answer to an Invitation.
    Invited,
    DigestWrong,
    UserNotFound,
}

/// What a Host concludes from an answer to its challenge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The digest is right.
    Right,
    /// The digest is wrong.
    Wrong,
    /// The user name is not known.
    UnknownUser,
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

    /// The challenge command, with the state `because` maps to.
    pub(crate) fn command(
        &self,
        nonce: Nonce,
        because: Because,
        identity: EndpointIdentity,
    ) -> Command {
        match self {
            Self::SharedSecret(_) => Command::AuthRequired(Box::new(AuthChallenge {
                state: match because {
                    Because::Invited => AuthState::First.into(),
                    Because::DigestWrong | Because::UserNotFound => AuthState::DigestWrong.into(),
                },
                nonce,
                identity,
            })),
            Self::Users(_) => Command::UserAuthRequired(Box::new(UserAuthChallenge {
                state: match because {
                    Because::Invited => UserAuthState::First.into(),
                    Because::DigestWrong => UserAuthState::DigestWrong.into(),
                    Because::UserNotFound => UserAuthState::UserNotFound.into(),
                },
                nonce,
                identity,
            })),
        }
    }

    /// The verdict on a Client's `answer` to this challenge.
    pub(crate) fn judge(&self, nonce: &Nonce, answer: Answer<'_>) -> Verdict {
        match (self, answer) {
            (Self::SharedSecret(secret), Answer::Secret(digest)) => {
                verdict(&Digest::of_secret(nonce, secret), digest)
            }
            (Self::Users(users), Answer::User(answer)) => users
                .iter()
                .find(|(name, _)| name == &answer.username)
                .map_or(Verdict::UnknownUser, |(name, password)| {
                    verdict(&Digest::of_user(nonce, name, password), &answer.digest)
                }),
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

/// Right when the digest is the one the Host computes.
fn verdict(expected: &Digest, got: &Digest) -> Verdict {
    if expected.matches(got) {
        Verdict::Right
    } else {
        Verdict::Wrong
    }
}
