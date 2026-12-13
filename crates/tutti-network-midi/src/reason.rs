//! The enumerated reasons and states a Command Packet carries (M2-124 Tables
//! 15, 17, 25, 27 and 32).
//!
//! A field of one of these enums is read as a [`MaybeReserved`](tutti_ump::reserved::MaybeReserved): a
//! value the table defines, or the reserved raw as it arrived. Tables 15 and
//! 17 reserve the values past the last one, and a later revision may define
//! them, so a command that carries one is read and written back unchanged and
//! its receiver decides what to do with it (the rule of M2-104 section 2.1.3
//! for a reserved value, which M2-124 section 5.3 takes for its reserved
//! bytes).

use tutti_midi_derive::WireEnum;

/// Why a Host asks for the shared secret again (M2-124 Table 15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum AuthState {
    /// The first challenge, in answer to an Invitation.
    #[wire(0x00)]
    First,
    /// The digest in the last Invitation with Authentication was wrong.
    #[wire(0x01)]
    DigestWrong,
}

/// Why a Host asks for a user name and password again (M2-124 Table 17).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum UserAuthState {
    /// The first challenge, in answer to an Invitation.
    #[wire(0x00)]
    First,
    /// The digest in the last Invitation with User Authentication was wrong.
    #[wire(0x01)]
    DigestWrong,
    /// The user name in the last Invitation with User Authentication is not
    /// one the Host knows.
    #[wire(0x02)]
    UserNotFound,
}

/// Why a Retransmit Error (M2-124 Table 32).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RetransmitErrorReason {
    /// Unknown.
    #[wire(0x00)]
    Unknown,
    /// The sender's transmit buffer no longer holds a requested command.
    #[wire(0x01)]
    BufferMiss,
}

/// Why a NAK (M2-124 Table 25).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum NakReason {
    /// Another reason; the text says which.
    #[wire(0x00)]
    Other,
    /// The receiver does not implement the command.
    #[wire(0x01)]
    NotSupported,
    /// The receiver implements the command but did not expect it now.
    #[wire(0x02)]
    NotExpected,
    /// The command's payload is missing or holds a value that cannot be used.
    #[wire(0x03)]
    Malformed,
    /// A Ping Reply carried an Id that was not sent.
    #[wire(0x20)]
    BadPingReply,
}

/// Why a Session ends (M2-124 Table 27).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ByeReason {
    /// Unknown or undefined.
    #[wire(0x00)]
    Unknown,
    /// The user ended the Session.
    #[wire(0x01)]
    UserTerminated,
    /// The sender is powering down.
    #[wire(0x02)]
    PowerDown,
    /// Missing UMP Data Commands cannot be recovered.
    #[wire(0x03)]
    TooManyMissingPackets,
    /// The peer stopped answering.
    #[wire(0x04)]
    Timeout,
    /// The sender is in no Established Session with the peer.
    #[wire(0x05)]
    SessionNotEstablished,
    /// A reply arrived to an Invitation that was never sent.
    #[wire(0x06)]
    NoPendingInvitation,
    /// A command broke the protocol, such as an Invitation without a name.
    #[wire(0x07)]
    ProtocolError,
    /// The Host has as many Sessions as it serves (Host to Client).
    #[wire(0x40)]
    TooManySessions,
    /// An authenticated Invitation came with no Invitation before it (Host to
    /// Client).
    #[wire(0x41)]
    NoPriorInvitation,
    /// The user at the Host did not accept the Session (Host to Client).
    #[wire(0x42)]
    UserDeclined,
    /// The digest was wrong (Host to Client).
    #[wire(0x43)]
    AuthenticationFailed,
    /// The user name is unknown (Host to Client).
    #[wire(0x44)]
    UsernameNotFound,
    /// The Host and the Client share no authentication method (Host to
    /// Client).
    #[wire(0x45)]
    NoMatchingAuthentication,
    /// The Client gave up on its Invitation (Client to Host).
    #[wire(0x80)]
    InvitationCanceled,
}
