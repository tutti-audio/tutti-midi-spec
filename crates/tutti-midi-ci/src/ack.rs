//! The status codes of the MIDI-CI ACK message (M2-101 §5.10, Table 14).

use tutti_midi1::U7;

use crate::management::{StatusCode, sealed};
use crate::timeout;

/// An ACK's status code and status data (M2-101 §5.10.2, Table 14).
///
/// A pair the table names is its variant; any other pair is
/// [`Other`](Self::Other), which holds it as it came, so every status read
/// writes back as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Status {
    /// `0x00`: success, do not retry.
    #[default]
    Ack,
    /// `0x10`: Timeout Wait. The status data is the time to wait.
    TimeoutWait(timeout::Wait),
    /// `0x11`: Flow Control, send the next Chunks (Property Exchange).
    FlowControlSendNextChunks,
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
