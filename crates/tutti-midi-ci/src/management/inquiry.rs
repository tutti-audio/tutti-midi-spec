//! [`InquiryError`]: why a question got no answer.

use super::StatusMessage;
use crate::nak;

/// Why a question to a device got no answer: it refused (NAK, M2-101 §5.11), or the time ran out
/// (§5.5.5, M2-103 §12.2).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::management::InquiryError;
///
/// assert_eq!(InquiryError::Timeout.to_string(), "no reply within the timeout");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum InquiryError {
    /// The device refused. [`StatusMessage::status`] says why.
    #[error("the Responder refused the inquiry: {0:?}")]
    Nak(StatusMessage<nak::Status>),
    /// No reply came in time.
    #[error("no reply within the timeout")]
    Timeout,
}
