//! [`InquiryError`]: how an Initiator's inquiry ends without an answer.

use super::StatusMessage;
use crate::nak;

/// Why an inquiry got no answer: the Responder refused it with a NAK (M2-101 §5.11), or the
/// wait for its reply ended (§5.5.5, M2-103 §12.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum InquiryError {
    /// The Responder sent a NAK: [`StatusMessage::status`] says why.
    #[error("the Responder refused the inquiry: {0:?}")]
    Refused(StatusMessage<nak::Status>),
    /// No reply came within the timeout.
    #[error("no reply within the timeout")]
    TimedOut,
}
