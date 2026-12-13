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

/// The Authentication State of an Invitation Reply: Authentication Required, which says why a
/// Host asks for the shared secret again (M2-124 section 6.7, Table 15 "Values for
/// Authentication State").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum AuthenticationState {
    /// 0x00, "First authentication request": the first challenge, in answer to an Invitation.
    #[wire(0x00)]
    FirstAuthenticationRequest,
    /// 0x01, "Previously provided Authentication Digest is not correct": the digest in the last
    /// Invitation with Authentication was wrong.
    #[wire(0x01)]
    DigestNotCorrect,
}

/// The Authentication State of an Invitation Reply: User Authentication Required, which says
/// why a Host asks for a user name and password again (M2-124 section 6.8, Table 17 "Values for
/// Invitation Reply: User Authentication Required").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum UserAuthenticationState {
    /// 0x00, "First authentication request": the first challenge, in answer to an Invitation.
    #[wire(0x00)]
    FirstAuthenticationRequest,
    /// 0x01, "Previously provided Authentication Digest is not correct": the digest in the last
    /// Invitation with User Authentication was wrong.
    #[wire(0x01)]
    DigestNotCorrect,
    /// 0x02, "Previously provided username is not found": the user name in the last Invitation
    /// with User Authentication is not one the Host knows.
    #[wire(0x02)]
    UsernameNotFound,
}

/// The Error Reason of a Retransmit Error Command, which says why a sender cannot retransmit
/// the UMP Data Commands that were requested (M2-124 section 7.2.4, Table 32 "List of Error
/// Reasons").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RetransmitErrorReason {
    /// 0x00, "Unknown".
    #[wire(0x00)]
    Unknown,
    /// 0x01, "Transmit buffer does not contain the UMP Data Command for the requested Sequence
    /// Number".
    #[wire(0x01)]
    TransmitBufferDoesNotContainCommand,
}

/// The NAK Reason of a NAK Command, which says why a command was refused (M2-124 section 6.15,
/// Table 25 "List of NAK Reasons").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum NakReason {
    /// 0x00, "Other": the Text Message field provides the NAK Reason.
    #[wire(0x00)]
    Other,
    /// 0x01, "Command Not Supported": the receiver does not implement the command.
    #[wire(0x01)]
    CommandNotSupported,
    /// 0x02, "Command Not Expected": the receiver implements the command but did not expect it
    /// now, for example an unsolicited Ping Reply.
    #[wire(0x02)]
    CommandNotExpected,
    /// 0x03, "Command Malformed": the command's payload is missing or holds a value that
    /// prevents parsing or using it.
    #[wire(0x03)]
    CommandMalformed,
    /// 0x20, "Bad Ping Reply": a Ping Reply carried an Id that was not sent.
    #[wire(0x20)]
    BadPingReply,
}

/// The Bye Reason of a Bye Command, which says why a Session ends (M2-124 section 6.16, Table 27
/// "List of Bye Reasons").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ByeReason {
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
