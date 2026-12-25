//! [`Handshake`]: the state of the first inquiry an initiator sends to a peer.

use core::time::Duration;

use crate::timeout::{self, has_passed};
use tutti_ump::Instant;

/// The state of the first inquiry sent to a peer (a Profile Inquiry, a Process Inquiry
/// Capabilities or a Property Exchange Capabilities): not yet sent, waiting for a
/// reply, or answered.
///
/// `K` is the type of the answer. `A` is data collected while waiting, such as the
/// replies received so far. Asking again keeps the earlier answer until the new one
/// arrives; a refusal or a timeout of the new inquiry discards it.
///
/// See M2-101 §7.2, §9.2 and M2-103 §8.5, the first inquiries of each Transaction.
#[derive(Clone, Copy, Debug)]
pub enum Handshake<K, A = ()> {
    /// Not asked, or the wait ended with a refusal or a timeout.
    Idle,
    /// The inquiry is out; the answer is not in.
    Inquiring {
        /// When the wait ends.
        wait: Option<Instant>,
        /// What the wait has collected.
        progress: A,
        /// The answer the peer gave before this inquiry, if it did.
        previous: Option<K>,
    },
    /// The peer answered.
    Reply(K),
}

impl<K, A> Handshake<K, A> {
    /// Starts an inquiry sent at `now` that waits `wait` for its answer.
    pub fn inquire(&mut self, now: Instant, wait: Duration, progress: A) {
        let previous = match core::mem::replace(self, Self::Idle) {
            Self::Reply(reply) => Some(reply),
            Self::Inquiring { previous, .. } => previous,
            Self::Idle => None,
        };
        *self = Self::Inquiring {
            wait: now.checked_add(wait),
            progress,
            previous,
        };
    }

    /// The answer, once it has come: while a new inquiry waits, the one before.
    pub fn reply(&self) -> Option<&K> {
        match self {
            Self::Reply(reply) => Some(reply),
            Self::Inquiring { previous, .. } => previous.as_ref(),
            Self::Idle => None,
        }
    }

    /// When the wait ends, or `None` with no wait and with a wait that never ends.
    pub fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Inquiring { wait, .. } => *wait,
            _ => None,
        }
    }

    /// Adds `wait` to the deadline of the wait, while there is one.
    pub fn extend(&mut self, wait: timeout::Wait) {
        if let Self::Inquiring { wait: deadline, .. } = self {
            *deadline = wait.extended(*deadline);
        }
    }

    /// What the wait has collected, while there is one.
    pub fn progress_mut(&mut self) -> Option<&mut A> {
        match self {
            Self::Inquiring { progress, .. } => Some(progress),
            _ => None,
        }
    }

    /// Returns `true` while the inquiry waits for its answer.
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Inquiring { .. })
    }

    /// Ends the wait without an answer if `now` has reached its deadline. Returns
    /// `true` if it did.
    pub fn on_timeout(&mut self, now: Instant) -> bool {
        if matches!(self, Self::Inquiring { wait, .. } if has_passed(*wait, now)) {
            *self = Self::Idle;
            true
        } else {
            false
        }
    }

    /// Ends the wait because the peer refused. Returns `true` if a wait was running.
    pub fn nak(&mut self) -> bool {
        let was = self.is_pending();
        if was {
            *self = Self::Idle;
        }
        was
    }
}
