//! Asking again when a request gets no reply.
//!
//! The specifications give no timeout and no number of attempts for requests such as UMP Endpoint
//! Discovery (see [`discovery::Initiator`](crate::discovery::Initiator)), so you choose both with a
//! [`Schedule`]. It does not read a clock: you pass the time as an [`Instant`].

use core::num::NonZeroU8;
use core::time::Duration;

use crate::Instant;

/// Counts the attempts at one request and says when the current one has timed out.
///
/// A request is sent up to `attempts` times, and each send waits `timeout` for a reply. M2-104
/// section 7.1 gives neither figure.
///
/// # Examples
///
/// Two attempts, 100 ms each:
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
///
/// // Send the second and last one.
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
    /// Creates a schedule for a request just sent at `now`.
    ///
    /// Each send waits `timeout`, and there are `attempts` sends in all, this one included.
    /// See the [type's example](Self#examples).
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
    ///
    /// See the example on [`Schedule`].
    #[must_use]
    pub fn is_due(self, now: Instant) -> bool {
        self.wait.is_some_and(|at| now >= at)
    }

    /// Returns when the current wait ends, or `None` if that time does not fit in an [`Instant`].
    ///
    /// See the example on [`Schedule`].
    #[must_use]
    pub const fn deadline(self) -> Option<Instant> {
        self.wait
    }

    /// Returns `true` if every attempt has been made.
    ///
    /// See the example on [`Schedule`].
    #[must_use]
    pub const fn is_exhausted(self) -> bool {
        self.sent >= self.attempts.get()
    }

    /// Records another send at `now` and starts waiting `timeout` for its reply.
    ///
    /// It does not refuse a send past the last one: check [`is_exhausted`](Self::is_exhausted)
    /// first.
    ///
    /// See the example on [`Schedule`].
    pub fn resend(&mut self, now: Instant) {
        self.wait = now.checked_add(self.timeout);
        self.sent = self.sent.saturating_add(1);
    }
}
