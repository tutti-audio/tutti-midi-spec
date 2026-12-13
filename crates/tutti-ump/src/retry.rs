//! Retrying a request that has no reply yet.
//!
//! The specifications give no timeout and no number of attempts for requests such as
//! UMP Endpoint Discovery (see [`discovery::Initiator`](crate::discovery::Initiator)),
//! so you choose both with a [`Schedule`]. A `Schedule` does not read a clock: pass the
//! current time as an [`Instant`] to each method.

use core::num::NonZeroU8;
use core::time::Duration;

use crate::Instant;

/// Tracks the attempts made at one request and when the current attempt times out.
///
/// M2-104 section 7.1 states no timeout or retry count for a request; both are the caller's.
///
/// A request is sent up to `attempts` times, and each send waits `timeout` for a reply.
///
/// # Examples
///
/// ```
/// use core::num::NonZeroU8;
/// use core::time::Duration;
/// use tutti_ump::Instant;
/// use tutti_ump::retry::Schedule;
///
/// let mut schedule = Schedule::new(
///     Instant::from_micros(0),
///     Duration::from_millis(100),
///     NonZeroU8::new(2).unwrap(),
/// );
/// assert!(!schedule.is_due(Instant::from_micros(50_000)));
/// assert!(schedule.is_due(Instant::from_micros(100_000)));
/// assert!(!schedule.is_exhausted());
/// schedule.resend(Instant::from_micros(100_000));
/// assert!(schedule.is_exhausted());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Schedule {
    timeout: Duration,
    attempts: NonZeroU8,
    sent: u8,
    wait: Option<Instant>,
}

impl Schedule {
    /// Starts a schedule for a request sent for the first time at `now`, which waits
    /// `timeout` for a reply, and is sent at most `attempts` times in all, the first
    /// included.
    #[must_use]
    pub fn new(now: Instant, timeout: Duration, attempts: NonZeroU8) -> Self {
        Self {
            timeout,
            attempts,
            sent: 1,
            wait: now.checked_add(timeout),
        }
    }

    /// Returns `true` if the wait for the last send's reply is over at `now`.
    #[must_use]
    pub fn is_due(self, now: Instant) -> bool {
        self.wait.is_some_and(|at| now >= at)
    }

    /// Returns the time at which the current wait ends, or `None` if it does not end
    /// (the time overflows [`Instant`]).
    #[must_use]
    pub const fn deadline(self) -> Option<Instant> {
        self.wait
    }

    /// Returns `true` if every attempt has been made.
    #[must_use]
    pub const fn is_exhausted(self) -> bool {
        self.sent >= self.attempts.get()
    }

    /// Records another attempt made at `now`, and starts waiting `timeout` for its reply.
    pub fn resend(&mut self, now: Instant) {
        self.wait = now.checked_add(self.timeout);
        self.sent = self.sent.saturating_add(1);
    }
}
