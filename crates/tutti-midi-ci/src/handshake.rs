//! [`Handshake`]: waiting for the answer to a first question.

use core::time::Duration;

use crate::timeout::{self, has_passed};
use tutti_ump::Instant;

/// Where a first question to a device stands: not asked, waiting, or answered.
///
/// Each initiator uses one for its opening question (M2-101 §7.2, §9.2; M2-103 §8.5). `K` is the
/// answer. `A` is what arrives while waiting.
///
/// Asking again keeps the old answer until the new one comes. A refusal or timeout drops it.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_midi_ci::handshake::Handshake;
/// use tutti_midi_ci::timeout::Wait;
/// use tutti_ump::Instant;
///
/// let mut asked: Handshake<u8> = Handshake::Idle;
/// asked.inquire(Instant::from_micros(0), Duration::from_secs(1), ());
/// assert!(asked.is_pending());
/// assert_eq!(asked.deadline(), Some(Instant::from_micros(1_000_000)));
/// // The device asks for half a second more.
/// asked.extend(Wait::new(5).unwrap());
/// assert!(!asked.on_timeout(Instant::from_micros(1_000_000)));
/// // No answer in that time either.
/// assert!(asked.on_timeout(Instant::from_micros(1_500_000)));
/// assert!(!asked.is_pending());
/// assert_eq!(asked.reply(), None);
/// ```
#[derive(Clone, Copy, Debug)]
pub enum Handshake<K, A = ()> {
    /// Not asked, or the wait ended with no answer.
    Idle,
    /// Waiting for the answer.
    Inquiring {
        /// When the wait ends.
        wait: Option<Instant>,
        /// What has arrived while waiting.
        progress: A,
        /// The answer from before, if any.
        previous: Option<K>,
    },
    /// The device answered.
    Reply(K),
}

impl<K, A> Handshake<K, A> {
    /// Starts waiting, from `now`, for `wait`.
    ///
    /// See the [`Handshake`] example.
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

    /// Returns the answer, or the previous one while a new question waits.
    pub fn reply(&self) -> Option<&K> {
        match self {
            Self::Reply(reply) => Some(reply),
            Self::Inquiring { previous, .. } => previous.as_ref(),
            Self::Idle => None,
        }
    }

    /// Returns when the wait ends, or `None` with no wait or one that never ends.
    pub fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Inquiring { wait, .. } => *wait,
            _ => None,
        }
    }

    /// Moves the end of the wait later by `wait`, if one is running.
    ///
    /// See the [`Handshake`] example.
    pub fn extend(&mut self, wait: timeout::Wait) {
        if let Self::Inquiring { wait: deadline, .. } = self {
            *deadline = wait.extended(*deadline);
        }
    }

    /// Returns what has arrived while waiting, if a wait is running.
    pub fn progress_mut(&mut self) -> Option<&mut A> {
        match self {
            Self::Inquiring { progress, .. } => Some(progress),
            _ => None,
        }
    }

    /// Returns `true` while waiting for the answer.
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Inquiring { .. })
    }

    /// Ends the wait if `now` has reached its end. Returns `true` if it did.
    ///
    /// See the [`Handshake`] example.
    pub fn on_timeout(&mut self, now: Instant) -> bool {
        if matches!(self, Self::Inquiring { wait, .. } if has_passed(*wait, now)) {
            *self = Self::Idle;
            true
        } else {
            false
        }
    }

    /// Ends the wait because the device refused. Returns `true` if a wait was running.
    pub fn nak(&mut self) -> bool {
        let was = self.is_pending();
        if was {
            *self = Self::Idle;
        }
        was
    }
}
