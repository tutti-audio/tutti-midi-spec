//! The enumerated reasons and states a Command Packet carries (M2-124 Tables 15, 17, 25, 27, 32).

/// Why a Host asks for the shared secret again (M2-124 Table 15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AuthState {
    /// The first challenge, in answer to an Invitation.
    First,
    /// The digest in the last Invitation with Authentication was wrong.
    DigestWrong,
}

/// Why a Host asks for a user name and password again (M2-124 Table 17).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UserAuthState {
    /// The first challenge, in answer to an Invitation.
    First,
    /// The digest in the last Invitation with User Authentication was wrong.
    DigestWrong,
    /// The user name in the last Invitation with User Authentication is not
    /// one the Host knows.
    UserNotFound,
}

/// Why a Retransmit Error (M2-124 Table 32).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RetransmitErrorReason {
    /// Unknown.
    Unknown,
    /// The sender's transmit buffer no longer holds a requested command.
    BufferMiss,
    /// A reserved value, kept as sent.
    Reserved(u8),
}

impl RetransmitErrorReason {
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Unknown => 0,
            Self::BufferMiss => 1,
            Self::Reserved(code) => code,
        }
    }

    pub(crate) const fn from_code(code: u8) -> Self {
        match code {
            0 => Self::Unknown,
            1 => Self::BufferMiss,
            code => Self::Reserved(code),
        }
    }
}

/// Why a NAK (M2-124 Table 25).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NakReason {
    /// Another reason; the text says which.
    Other,
    /// The receiver does not implement the command.
    NotSupported,
    /// The receiver implements the command but did not expect it now.
    NotExpected,
    /// The command's payload is missing or holds a value that cannot be used.
    Malformed,
    /// A Ping Reply carried an Id that was not sent.
    BadPingReply,
    /// A reserved value, kept as sent.
    Reserved(u8),
}

impl NakReason {
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Other => 0x00,
            Self::NotSupported => 0x01,
            Self::NotExpected => 0x02,
            Self::Malformed => 0x03,
            Self::BadPingReply => 0x20,
            Self::Reserved(code) => code,
        }
    }

    pub(crate) const fn from_code(code: u8) -> Self {
        match code {
            0x00 => Self::Other,
            0x01 => Self::NotSupported,
            0x02 => Self::NotExpected,
            0x03 => Self::Malformed,
            0x20 => Self::BadPingReply,
            code => Self::Reserved(code),
        }
    }
}

/// Why a Session ends (M2-124 Table 27).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ByeReason {
    /// Unknown or undefined.
    Unknown,
    /// The user ended the Session.
    UserTerminated,
    /// The sender is powering down.
    PowerDown,
    /// Missing UMP Data Commands cannot be recovered.
    TooManyMissingPackets,
    /// The peer stopped answering.
    Timeout,
    /// The sender is in no Established Session with the peer.
    SessionNotEstablished,
    /// A reply arrived to an Invitation that was never sent.
    NoPendingInvitation,
    /// A command broke the protocol, such as an Invitation without a name.
    ProtocolError,
    /// The Host has as many Sessions as it serves (Host to Client).
    TooManySessions,
    /// An authenticated Invitation came with no Invitation before it (Host to
    /// Client).
    NoPriorInvitation,
    /// The user at the Host did not accept the Session (Host to Client).
    UserDeclined,
    /// The digest was wrong (Host to Client).
    AuthenticationFailed,
    /// The user name is unknown (Host to Client).
    UsernameNotFound,
    /// The Host and the Client share no authentication method (Host to
    /// Client).
    NoMatchingAuthentication,
    /// The Client gave up on its Invitation (Client to Host).
    InvitationCanceled,
    /// A reserved value, kept as sent.
    Reserved(u8),
}

impl ByeReason {
    /// The Bye Reason code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Unknown => 0x00,
            Self::UserTerminated => 0x01,
            Self::PowerDown => 0x02,
            Self::TooManyMissingPackets => 0x03,
            Self::Timeout => 0x04,
            Self::SessionNotEstablished => 0x05,
            Self::NoPendingInvitation => 0x06,
            Self::ProtocolError => 0x07,
            Self::TooManySessions => 0x40,
            Self::NoPriorInvitation => 0x41,
            Self::UserDeclined => 0x42,
            Self::AuthenticationFailed => 0x43,
            Self::UsernameNotFound => 0x44,
            Self::NoMatchingAuthentication => 0x45,
            Self::InvitationCanceled => 0x80,
            Self::Reserved(code) => code,
        }
    }

    /// The reason a Bye Reason code names.
    #[must_use]
    pub const fn from_code(code: u8) -> Self {
        match code {
            0x00 => Self::Unknown,
            0x01 => Self::UserTerminated,
            0x02 => Self::PowerDown,
            0x03 => Self::TooManyMissingPackets,
            0x04 => Self::Timeout,
            0x05 => Self::SessionNotEstablished,
            0x06 => Self::NoPendingInvitation,
            0x07 => Self::ProtocolError,
            0x40 => Self::TooManySessions,
            0x41 => Self::NoPriorInvitation,
            0x42 => Self::UserDeclined,
            0x43 => Self::AuthenticationFailed,
            0x44 => Self::UsernameNotFound,
            0x45 => Self::NoMatchingAuthentication,
            0x80 => Self::InvitationCanceled,
            code => Self::Reserved(code),
        }
    }
}

pub(crate) const fn auth_state_code(state: AuthState) -> u8 {
    match state {
        AuthState::First => 0,
        AuthState::DigestWrong => 1,
    }
}

pub(crate) const fn user_auth_state_code(state: UserAuthState) -> u8 {
    match state {
        UserAuthState::First => 0,
        UserAuthState::DigestWrong => 1,
        UserAuthState::UserNotFound => 2,
    }
}
