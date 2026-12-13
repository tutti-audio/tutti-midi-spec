//! [`Handshake`]: where an Initiator's opening inquiry stands.

use std::time::Duration;

use crate::TimeoutWait;
use crate::wait::passed as deadline_passed;
use tutti_ump::Instant;

/// The opening inquiry of an Initiator with one peer (Profile Inquiry, Process
/// Inquiry Capabilities, Property Exchange Capabilities): not answered, waiting
/// for the answer, or answered.
///
/// `A` is what the Initiator keeps while it waits (Profile Replies heard so far)
/// and `K` what the answer gives. Asking again keeps the answer until the new
/// one arrives, so what the peer said before still holds while it is asked; a
/// refusal or a timeout of the new inquiry drops it.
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
    /// The inquiry goes out at `now` and waits `wait`.
    pub fn inquire(&mut self, now: Instant, wait: Duration, progress: A) {
        let previous = match std::mem::replace(self, Self::Idle) {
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
    pub fn extend_wait(&mut self, wait: TimeoutWait) {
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

    /// Whether the inquiry is waiting.
    pub fn is_asking(&self) -> bool {
        matches!(self, Self::Inquiring { .. })
    }

    /// The wait ends without an answer when `now` is at its deadline; whether it did.
    pub fn expire(&mut self, now: Instant) -> bool {
        if matches!(self, Self::Inquiring { wait, .. } if deadline_passed(*wait, now)) {
            *self = Self::Idle;
            true
        } else {
            false
        }
    }

    /// The wait ends without an answer; whether one was running.
    pub fn refuse(&mut self) -> bool {
        let was = self.is_asking();
        if was {
            *self = Self::Idle;
        }
        was
    }
}
