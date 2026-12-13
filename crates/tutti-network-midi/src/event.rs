//! What a session machine reports to its application.

use std::net::SocketAddr;

use tutti_ump::Ump;
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Losses;

use crate::{ByeReason, CommandCode, EndpointIdentity, NakReason, NonceError, SequenceNumber};

/// The six states a Client or Host is in with respect to one peer (M2-124
/// section 6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SessionState {
    /// Neither has invited the other.
    Idle,
    /// An Invitation is out and unanswered, or answered Pending.
    PendingInvitation,
    /// A Host has asked for authentication and holds the nonce.
    AuthenticationRequired,
    /// UMP Data Commands flow.
    Established,
    /// A Session Reset is out and unanswered.
    PendingSessionReset,
    /// A Bye is out and unanswered.
    PendingBye,
}

/// Which end ended a Session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndedBy {
    /// This endpoint sent the Bye, or gave up.
    Local,
    /// The peer sent the Bye.
    Remote,
}

/// Why a Host did not admit a Client that answered its challenge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AuthFailure {
    /// The Host did not accept the digest (Table 15 and Table 17, "Previously provided Authentication Digest is not correct").
    DigestNotCorrect,
    /// The Host does not know the user name (Table 17, "Previously provided username is not found").
    UsernameNotFound,
}

/// Something that happened to a Session, returned by [`Client::next_event`](crate::Client::next_event)
/// and [`Host::next_event`](crate::Host::next_event).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A Session is Established with a peer.
    Established {
        /// The peer's address.
        peer: SocketAddr,
        /// Who the peer says it is.
        remote: EndpointIdentity,
    },
    /// An Invitation waits for the application: accept it with
    /// [`Host::accept`](crate::Host::accept) or refuse it with
    /// [`Host::decline`](crate::Host::decline).
    Confirm {
        /// The peer's address.
        peer: SocketAddr,
        /// Who the peer says it is.
        remote: EndpointIdentity,
    },
    /// A UMP arrived, in the order it was sent.
    Ump {
        /// The peer's address.
        peer: SocketAddr,
        /// The packet.
        packet: Ump,
    },
    /// UMP Data Commands never arrived and cannot be recovered: the
    /// application may release notes that were left sounding.
    DataLost {
        /// The peer's address.
        peer: SocketAddr,
        /// The first sequence number that was lost.
        first: SequenceNumber,
        /// How many UMP Data Commands in a row were lost, starting at `first`.
        count: Losses,
    },
    /// Both ends reset the sequence numbers and flushed their buffers; the
    /// application may release notes that were left sounding.
    Reset {
        /// The peer's address.
        peer: SocketAddr,
    },
    /// The Session or the pending Invitation ended.
    Closed {
        /// The peer's address.
        peer: SocketAddr,
        /// Which end ended it.
        ended_by: EndedBy,
        /// Why the Session ended, as the peer or this endpoint stated it.
        reason: MaybeReserved<ByeReason>,
    },
    /// The Host could not issue a nonce to an Invitation that needs one, and
    /// refused the Invitation.
    NonceError {
        /// The peer's address.
        peer: SocketAddr,
        /// Why: the nonce source had no random bytes to give.
        error: NonceError,
    },
    /// A Client's authentication did not succeed.
    AuthenticationFailed {
        /// The peer's address.
        peer: SocketAddr,
        /// Why the Host did not accept the Client's answer.
        failure: AuthFailure,
    },
    /// The peer refused a command with a NAK.
    Nak {
        /// The peer's address.
        peer: SocketAddr,
        /// The reason the peer gave for refusing the command.
        reason: MaybeReserved<NakReason>,
        /// The Command Code of the command that was refused.
        refused: MaybeReserved<CommandCode>,
    },
}

/// A datagram to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transmit {
    /// Where to send it.
    pub to: SocketAddr,
    /// The datagram: a UDP packet that starts with the signature (M2-124
    /// section 5).
    pub datagram: Vec<u8>,
}

/// Why UMP cannot be sent.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum SendError {
    /// No Session is Established with the peer.
    #[error("no Session is established with the peer (state {state:?})")]
    NotEstablished {
        /// The state the peer is in.
        state: SessionState,
    },
}
