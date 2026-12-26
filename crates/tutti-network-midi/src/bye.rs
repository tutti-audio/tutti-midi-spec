//! Saying goodbye, called a *Bye*, which ends a connection (M2-124 section 6.16).
//!
//! A Bye says why, as a [`Reason`] from Table 27. A receiver reads it as a
//! [`MaybeReserved`](tutti_ump::reserved::MaybeReserved), which keeps a value the table does not
//! define.

use tutti_midi_derive::WireEnum;

/// Why a connection ends (M2-124 section 6.16, Table 27).
///
/// # Examples
///
/// ```
/// use tutti_network_midi::bye::Reason;
///
/// assert_ne!(Reason::Timeout, Reason::PowerDown);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Reason {
    /// 0x00: unknown or undefined.
    #[wire(0x00)]
    UnknownOrUndefined,
    /// 0x01: the user ended the connection.
    #[wire(0x01)]
    UserTerminatedSession,
    /// 0x02: the sender is powering down.
    #[wire(0x02)]
    PowerDown,
    /// 0x03: too many missing MIDI messages to recover.
    #[wire(0x03)]
    TooManyMissingUmpPackets,
    /// 0x04: no answer in time, for example too many bad or missing Ping replies.
    #[wire(0x04)]
    Timeout,
    /// 0x05: one side believes there is a connection and the other does not.
    #[wire(0x05)]
    SessionNotEstablished,
    /// 0x06: there is no pending connection.
    #[wire(0x06)]
    NoPendingSession,
    /// 0x07: a broken rule, such as an invitation with no name or ID.
    #[wire(0x07)]
    ProtocolError,
    /// 0x40: the Host has too many connections already (Host to Client).
    #[wire(0x40)]
    TooManyOpenedSessions,
    /// 0x41: a password was sent without an invitation first (Host to Client).
    #[wire(0x41)]
    MissingPriorInvitation,
    /// 0x42: a person at the Host turned the invitation down (Host to Client).
    #[wire(0x42)]
    UserDidNotAccept,
    /// 0x43: the password was wrong (Host to Client).
    #[wire(0x43)]
    AuthenticationFailed,
    /// 0x44: the username is unknown (Host to Client).
    #[wire(0x44)]
    UsernameNotFound,
    /// 0x45: the two share no way to check a password (Host to Client).
    #[wire(0x45)]
    NoMatchingAuthenticationMethod,
    /// 0x80: the Client withdrew its invitation (Client to Host).
    #[wire(0x80)]
    InvitationCanceled,
}
