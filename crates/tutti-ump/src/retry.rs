//! A request sent again until it is answered, for the initiators that wait on a peer: the
//! UMP Endpoint [`discovery::Initiator`](crate::discovery::Initiator) and the Device
//! Inquiry of `tutti_universal_sysex`.
//!
//! No spec gives a timeout or a number of sends for these requests, so a [`Schedule`]
//! takes both. It reads no clock: every method takes the `now` it is asked at, as the
//! time elapsed since an origin the caller chooses (a monotonic clock read at start).

use core::num::NonZeroU8;
use core::time::Duration;

/// A request sent up to `attempts` times, each awaited for `timeout`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Schedule {
    timeout: Duration,
    attempts: NonZeroU8,
    sent: u8,
    wait: Option<Duration>,
}

impl Schedule {
    /// A request sent for the first time at `now`, awaited for `timeout`, and sent at most
    /// `attempts` times in all, the first included.
    #[must_use]
    pub fn first(now: Duration, timeout: Duration, attempts: NonZeroU8) -> Self {
        Self {
            timeout,
            attempts,
            sent: 1,
            wait: now.checked_add(timeout),
        }
    }

    /// Whether the last send's wait is over at `now`.
    #[must_use]
    pub fn due(self, now: Duration) -> bool {
        self.wait.is_some_and(|at| now >= at)
    }

    /// The time the last send's wait ends.
    #[must_use]
    pub const fn deadline(self) -> Option<Duration> {
        self.wait
    }

    /// Whether every send is made.
    #[must_use]
    pub const fn spent(self) -> bool {
        self.sent >= self.attempts.get()
    }

    /// The request is sent again at `now`, awaited for the timeout.
    pub fn resend(&mut self, now: Duration) {
        self.wait = now.checked_add(self.timeout);
        self.sent = self.sent.saturating_add(1);
    }
}
