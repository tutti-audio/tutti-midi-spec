//! What a Session is and how it ends (M2-124 section 6, "Session Commands").
//!
//! [`State`] is one of the six states of section 6.1, [`EndedBy`] says which end sent the Bye of
//! section 6.16, and [`SendError`] says why UMP cannot go out because no Session is Established
//! (section 7.1).

/// One of the six states a Client or Host is in with respect to one peer (M2-124 section 6.1,
/// "Session States").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    /// Neither has invited the other.
    Idle,
    /// An Invitation is out and unanswered, or answered Pending.
    PendingInvitation,
    /// A Host has asked for authentication and holds the nonce.
    AuthenticationRequired,
    /// UMP Data Commands flow ("Established Session").
    EstablishedSession,
    /// A Session Reset is out and unanswered.
    PendingSessionReset,
    /// A Bye is out and unanswered.
    PendingBye,
}

/// Which end ended a Session (M2-124 section 6.16, "Bye": either end sends a Bye to end a Session
/// or to terminate a pending Invitation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndedBy {
    /// This endpoint sent the Bye, or gave up.
    Local,
    /// The peer sent the Bye.
    Remote,
}

/// Why UMP cannot be sent (M2-124 section 7.1, "UMP Data Command": UMP Data Commands flow only in
/// an Established Session).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum SendError {
    /// No Session is Established with the peer.
    #[error("no Session is established with the peer (state {state})")]
    SessionNotEstablished {
        /// The state the peer is in.
        state: State,
    },
}

impl core::fmt::Display for State {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Idle => "idle",
            Self::PendingInvitation => "pending invitation",
            Self::AuthenticationRequired => "authentication required",
            Self::EstablishedSession => "established session",
            Self::PendingSessionReset => "pending session reset",
            Self::PendingBye => "pending bye",
        })
    }
}
