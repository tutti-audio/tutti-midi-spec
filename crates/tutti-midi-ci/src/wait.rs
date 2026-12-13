//! The Timeout Wait ACK (M2-101 §5.10, Table 14): how long it asks to wait, and helpers
//! that compare and extend deadlines.

use std::time::Duration;
use tutti_ump::Instant;
use tutti_units::Unit;

/// How long a Timeout Wait asks to keep a transaction open: 0 to 127 tenths of
/// a second, 0 to 12.7 s (M2-101 Table 14, M2-103 §12.2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a timeout wait (0 to 127 tenths of a second)",
    valid = |raw| raw <= 127
))]
pub struct TimeoutWait(u8);

impl TimeoutWait {
    /// Returns the wait as a [`Duration`].
    #[must_use]
    pub const fn duration(self) -> Duration {
        Duration::from_millis(self.get() as u64 * 100)
    }

    /// Returns `deadline` moved later by this wait (M2-103 §12.2.1: the wait is added
    /// to the current timeout period).
    ///
    /// A deadline of `None` (never) stays `None`, and so does one that the wait would
    /// push past the largest [`Instant`].
    #[must_use]
    pub fn extended(self, deadline: Option<Instant>) -> Option<Instant> {
        deadline.and_then(|at| at.checked_add(self.duration()))
    }
}

/// Returns whether `deadline` has been reached at `now`: at the deadline itself and
/// after. A deadline of `None` (never) is never reached.
pub fn has_passed(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_some_and(|at| now >= at)
}

/// Returns the earlier of two deadlines, treating `None` as never.
pub fn earlier(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests;
