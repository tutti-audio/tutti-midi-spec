//! The status codes of the "no" message, NAK (M2-101 §5.11, Table 16).

use tutti_midi1::U7;

use crate::management::{StatusCode, sealed};
use crate::property_exchange::Role;
use crate::timeout;

/// Why a device says "no": the status code and data of a NAK (M2-101 §5.11.2, Table 16).
///
/// A pair the table does not name, including the reserved `0x60` to `0x7F`, is
/// [`Other`](Self::Other), so whatever was read can be written back.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::management::StatusCode;
/// use tutti_midi_ci::nak::Status;
///
/// assert_eq!(Status::default(), Status::Nak);
/// assert_eq!(Status::MessageNotSupported.code().get(), 0x01);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Status {
    /// No, and do not retry (`0x00`).
    #[default]
    Nak,
    /// The message is not supported (`0x01`).
    MessageNotSupported,
    /// The MIDI-CI version is not supported (`0x02`).
    VersionNotSupported,
    /// The Channel, Group or Function Block is not in use (`0x03`).
    NotInUse,
    /// The Profile is not supported there (`0x04`).
    ProfileNotSupported,
    /// Send the last chunk again (`0x12`).
    FlowControlResendMostRecentChunk,
    /// The Responder or the Initiator ends the exchange (`0x20`).
    TerminatesTransaction(Role),
    /// Chunks arrived out of order and cannot be recovered (`0x21`).
    ChunksOutOfSequence,
    /// Something went wrong; try again (`0x40`).
    Error,
    /// The message was broken (`0x41`).
    Malformed,
    /// A wait ran out (`0x42`).
    Timeout,
    /// Busy; try again after this long (`0x43`).
    Busy(timeout::Wait),
    /// A code the table does not name.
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
