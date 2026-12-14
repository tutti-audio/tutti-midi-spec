//! The status codes of the MIDI-CI NAK message (M2-101 §5.11, Table 16).

use tutti_midi1::U7;

use crate::management::{StatusCode, sealed};
use crate::property_exchange::Role;
use crate::timeout;

/// A NAK's status code and status data (M2-101 §5.11.2, Table 16).
///
/// A pair the table names is its variant; any other pair (including the
/// reserved codes `0x60` to `0x7F`) is [`Other`](Self::Other), which holds it
/// as it came, so every status read writes back as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Status {
    /// `0x00`: generic failure, do not retry.
    #[default]
    Nak,
    /// `0x01`: the MIDI-CI message is not supported.
    MessageNotSupported,
    /// `0x02`: the MIDI-CI version is not supported.
    VersionNotSupported,
    /// `0x03`: the Channel, Group or Function Block is not in use.
    NotInUse,
    /// `0x04`: the Profile is not supported on the requested Channel, Group
    /// or Function Block.
    ProfileNotSupported,
    /// `0x12`: Flow Control, resend the most recent Chunk.
    FlowControlResendMostRecentChunk,
    /// `0x20`: the responder (status data 0) or the initiator (status data 1)
    /// terminates the transaction.
    TerminatesTransaction(Role),
    /// `0x21`: Property Exchange Chunks are out of sequence and cannot be
    /// recovered.
    ChunksOutOfSequence,
    /// `0x40`: an error occurred and a retry is recommended.
    Error,
    /// `0x41`: the message was malformed.
    Malformed,
    /// `0x42`: a timeout has occurred.
    Timeout,
    /// `0x43`: busy, try again after the status data's time.
    Busy(timeout::Wait),
    /// A status code and data the table does not name.
    Other {
        /// The status code.
        code: U7,
        /// The status data.
        data: U7,
    },
}

impl sealed::Sealed for Status {}

impl StatusCode for Status {
    const NAME: &'static str = "Nak";

    fn from_wire(code: U7, data: U7) -> Self {
        let other = Self::Other { code, data };
        match (code.get(), data.get()) {
            (0x00, 0x00) => Self::Nak,
            (0x01, 0x00) => Self::MessageNotSupported,
            (0x02, 0x00) => Self::VersionNotSupported,
            (0x03, 0x00) => Self::NotInUse,
            (0x04, 0x00) => Self::ProfileNotSupported,
            (0x12, 0x00) => Self::FlowControlResendMostRecentChunk,
            (0x20, 0x00) => Self::TerminatesTransaction(Role::Responder),
            (0x20, 0x01) => Self::TerminatesTransaction(Role::Initiator),
            (0x21, 0x00) => Self::ChunksOutOfSequence,
            (0x40, 0x00) => Self::Error,
            (0x41, 0x00) => Self::Malformed,
            (0x42, 0x00) => Self::Timeout,
            (0x43, wait) => timeout::Wait::new(wait).map_or(other, Self::Busy),
            _ => other,
        }
    }

    fn code(self) -> U7 {
        match self {
            Self::Nak => U7::masked(0x00),
            Self::MessageNotSupported => U7::masked(0x01),
            Self::VersionNotSupported => U7::masked(0x02),
            Self::NotInUse => U7::masked(0x03),
            Self::ProfileNotSupported => U7::masked(0x04),
            Self::FlowControlResendMostRecentChunk => U7::masked(0x12),
            Self::TerminatesTransaction(_) => U7::masked(0x20),
            Self::ChunksOutOfSequence => U7::masked(0x21),
            Self::Error => U7::masked(0x40),
            Self::Malformed => U7::masked(0x41),
            Self::Timeout => U7::masked(0x42),
            Self::Busy(_) => U7::masked(0x43),
            Self::Other { code, .. } => code,
        }
    }

    fn data(self) -> U7 {
        match self {
            Self::TerminatesTransaction(Role::Initiator) => U7::masked(0x01),
            Self::Busy(wait) => U7::masked(wait.get()),
            Self::Other { data, .. } => data,
            _ => U7::masked(0x00),
        }
    }
}
