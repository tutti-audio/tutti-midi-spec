//! [`Handshake`]: where an Initiator's opening inquiry stands.

use std::time::Duration;

use crate::deadline::passed as deadline_passed;
use web_time::Instant;

/// The opening inquiry of an Initiator with one peer (Property Exchange
/// Capabilities): not answered, waiting for the answer, or answered.
///
/// `K` is what the answer gives. Asking again keeps the answer until the new one
/// arrives, so what the peer said before stays readable.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Handshake<K> {
    /// Nothing asked, or the last ask was refused or timed out.
    Unanswered,
    /// Asked and waiting.
    Asking {
        /// When the wait ends, or `None` for a wait that never does.
        wait: Option<Instant>,
        /// The answer from before this ask.
        previous: Option<K>,
    },
    /// The answer.
    Answered(K),
}

impl<K> Handshake<K> {
    /// Starts waiting for an answer for `wait`.
    pub(crate) fn ask(&mut self, now: Instant, wait: Duration) {
        let previous = match std::mem::replace(self, Self::Unanswered) {
            Self::Answered(answer) => Some(answer),
            Self::Asking { previous, .. } => previous,
            Self::Unanswered => None,
        };
        *self = Self::Asking {
            wait: now.checked_add(wait),
            previous,
        };
    }

    /// The latest answer, the earlier one while a new ask is open.
    pub(crate) fn answer(&self) -> Option<&K> {
        match self {
            Self::Answered(answer) => Some(answer),
            Self::Asking { previous, .. } => previous.as_ref(),
            Self::Unanswered => None,
        }
    }

    /// When the wait ends.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Asking { wait, .. } => *wait,
            _ => None,
        }
    }

    /// Whether an ask is open.
    pub(crate) fn is_asking(&self) -> bool {
        matches!(self, Self::Asking { .. })
    }

    /// Ends an open ask whose wait has passed at `now`; whether it did.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        if matches!(self, Self::Asking { wait, .. } if deadline_passed(*wait, now)) {
            *self = Self::Unanswered;
            true
        } else {
            false
        }
    }

    /// Ends an open ask that was refused; whether one was open.
    pub(crate) fn refuse(&mut self) -> bool {
        let was = self.is_asking();
        if was {
            *self = Self::Unanswered;
        }
        was
    }
}
