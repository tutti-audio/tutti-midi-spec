//! The Timeout Wait ACK (M2-101 §5.10, Table 14): how long it asks, and how a
//! transaction's deadline takes it.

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
    /// The wait.
    #[must_use]
    pub const fn duration(self) -> Duration {
        Duration::from_millis(self.get() as u64 * 100)
    }

    /// `deadline` with this wait added (M2-103 §12.2.1: the wait is added to the
    /// current timeout period).
    ///
    /// A deadline that never passes (`None`) stays so, and so does one pushed past
    /// what the clock represents.
    #[must_use]
    pub fn extended(self, deadline: Option<Instant>) -> Option<Instant> {
        deadline.and_then(|at| at.checked_add(self.duration()))
    }
}

/// Whether a deadline's time is up at `now`: at the deadline itself, and after. A
/// deadline that never passes (`None`) is never up.
pub fn passed(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_some_and(|at| now >= at)
}

/// The earlier of two deadlines, a wait bounded by both; `None` never passes, so it
/// bounds nothing.
pub fn sooner(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests;
