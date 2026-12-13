//! Bye, which ends a Session or a pending Invitation (M2-124 section 6.16, "Bye").
//!
//! A Bye carries a [`Reason`] from Table 27, in a field a receiver reads as a
//! [`MaybeReserved`](tutti_ump::reserved::MaybeReserved): a value the table defines, or the
//! reserved raw as it arrived.

use tutti_midi_derive::WireEnum;

/// The Bye Reason of a Bye Command, which says why a Session ends (M2-124 section 6.16, Table 27
/// "List of Bye Reasons").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Reason {
    /// 0x00, "Unknown or Undefined".
    #[wire(0x00)]
    UnknownOrUndefined,
    /// 0x01, "User terminated session".
    #[wire(0x01)]
    UserTerminatedSession,
    /// 0x02, "Power Down": the sender is powering down.
    #[wire(0x02)]
    PowerDown,
    /// 0x03, "Too Many Missing UMP Packets - cannot recover".
    #[wire(0x03)]
    TooManyMissingUmpPackets,
    /// 0x04, "Timeout": for example too many bad or missing ping responses.
    #[wire(0x04)]
    Timeout,
    /// 0x05, "Session Not Established": for example one Endpoint believes it is in an
    /// Established Session and the other is not.
    #[wire(0x05)]
    SessionNotEstablished,
    /// 0x06, "No Pending Session".
    #[wire(0x06)]
    NoPendingSession,
    /// 0x07, "Protocol Error": for example the UMP Endpoint Name or Product Instance Id is
    /// missing from an Invitation.
    #[wire(0x07)]
    ProtocolError,
    /// 0x40, "Invitation Failed: too many opened sessions" (Host to Client).
    #[wire(0x40)]
    TooManyOpenedSessions,
    /// 0x41, "Invitation With Authentication Rejected: missing prior invitation attempt without
    /// authentication" (Host to Client).
    #[wire(0x41)]
    MissingPriorInvitation,
    /// 0x42, "Invitation Rejected: user did not accept session" (Host to Client).
    #[wire(0x42)]
    UserDidNotAccept,
    /// 0x43, "Invitation Rejected: authentication failed" (Host to Client).
    #[wire(0x43)]
    AuthenticationFailed,
    /// 0x44, "Invitation Rejected: username not found" (Host to Client).
    #[wire(0x44)]
    UsernameNotFound,
    /// 0x45, "No Matching Authentication Method" (Host to Client).
    #[wire(0x45)]
    NoMatchingAuthenticationMethod,
    /// 0x80, "Invitation Canceled" (Client to Host).
    #[wire(0x80)]
    InvitationCanceled,
}
