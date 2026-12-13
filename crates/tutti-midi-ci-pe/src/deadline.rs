//! When a deadline is up.

use web_time::Instant;

/// Whether a deadline's time is up at `now`: at the deadline itself, and after. A
/// deadline that never passes (`None`) is never up.
pub(crate) fn passed(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_some_and(|at| now >= at)
}

/// The earlier of two deadlines, where `None` is no deadline.
pub(crate) fn sooner(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}
