//! Where a connection stands and how it ends (M2-124 section 6).
//!
//! A connection is a *Session*. [`State`] is one of its six states (section 6.1), [`EndedBy`] says
//! which side said goodbye (section 6.16), and [`SendError`] says why MIDI cannot be sent
//! (section 7.1).

/// Where a Client or Host stands with one other side (M2-124 section 6.1).
///
/// # Examples
///
/// ```
/// use tutti_network_midi::session::State;
///
/// assert_eq!(State::Idle.to_string(), "idle");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    /// Neither side has invited the other.
    Idle,
    /// An invitation was sent and is not yet answered, or was answered "pending".
    PendingInvitation,
    /// The Host has asked for a password and has given a random string for it.
    AuthenticationRequired,
    /// The connection is up and MIDI flows.
    EstablishedSession,
    /// A request to restart the packet numbering is not yet answered.
    PendingSessionReset,
    /// A goodbye is not yet answered.
    PendingBye,
}

/// Which side ended a connection (M2-124 section 6.16).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndedBy {
    /// This side sent the goodbye, or gave up.
    Local,
    /// The other side sent the goodbye.
    Remote,
}

/// Why MIDI cannot be sent.
///
/// MIDI flows only in an established connection (M2-124 section 7.1).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum SendError {
    /// No connection is established with the other side.
    #[error("no Session is established with the peer (state {state})")]
    SessionNotEstablished {
        /// Where the connection stands instead.
        state: State,
    },
    /// The other side answered that it does not support UMP Data, so none is sent again in this
    /// connection (M2-124 section 5.5).
    #[error("the peer does not support the UMP Data Command")]
    NotSupportedByPeer,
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
