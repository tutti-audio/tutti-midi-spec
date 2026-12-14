//! Deadlines as `Option<Instant>`, where `None` is a deadline that never passes.

use tutti_ump::Instant;

/// Returns whether `deadline` has been reached at `now`: at the deadline itself and
/// after. A deadline of `None` (never) is never reached.
pub(crate) fn has_passed(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_some_and(|at| now >= at)
}

/// Returns the earlier of two deadlines, treating `None` as never.
pub(crate) fn earlier(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests;
