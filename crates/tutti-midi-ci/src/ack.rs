//! The status codes of the "yes" message, ACK (M2-101 §5.10, Table 14).

use tutti_midi1::U7;

use crate::management::{StatusCode, sealed};
use crate::timeout;

/// Why a device says "yes": the status code and data of an ACK (M2-101 §5.10.2, Table 14).
///
/// A pair the table does not name is [`Other`](Self::Other), so whatever was read can be written
/// back.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::ack::Status;
/// use tutti_midi_ci::management::StatusCode;
///
/// assert_eq!(Status::default(), Status::Ack);
/// assert_eq!(Status::Ack.code().get(), 0x00);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Status {
    /// Success; do not retry (`0x00`).
    #[default]
    Ack,
    /// Wait longer, by this much (`0x10`).
    TimeoutWait(timeout::Wait),
    /// Send the next chunks of a Property Exchange message (`0x11`).
    FlowControlSendNextChunks,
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
    const NAME: &'static str = "Ack";

    fn from_wire(code: U7, data: U7) -> Self {
        match (code.get(), data.get()) {
            (0x00, 0x00) => Self::Ack,
            (0x10, wait) => {
                timeout::Wait::new(wait).map_or(Self::Other { code, data }, Self::TimeoutWait)
            }
            (0x11, 0x00) => Self::FlowControlSendNextChunks,
            _ => Self::Other { code, data },
        }
    }

    fn code(self) -> U7 {
        match self {
            Self::Ack => U7::masked(0x00),
            Self::TimeoutWait(_) => U7::masked(0x10),
            Self::FlowControlSendNextChunks => U7::masked(0x11),
            Self::Other { code, .. } => code,
        }
    }

    fn data(self) -> U7 {
        match self {
            Self::TimeoutWait(wait) => U7::masked(wait.get()),
            Self::Ack | Self::FlowControlSendNextChunks => U7::masked(0x00),
            Self::Other { data, .. } => data,
        }
    }
}
