//! Waiting longer: the "wait a little more" answer and deadlines (M2-101 §5.10, Table 14).

use core::time::Duration;
use tutti_ump::Instant;
use tutti_units::Unit;

/// How much longer a device asks you to wait: 0 to 127 tenths of a second, up to 12.7 s
/// (M2-101 Table 14, M2-103 §12.2.1).
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_midi_ci::timeout::Wait;
///
/// assert_eq!(Wait::new(20).unwrap().duration(), Duration::from_secs(2));
/// assert!(Wait::new(128).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a timeout wait (0 to 127 tenths of a second)",
    valid = |raw| raw <= 127
))]
pub struct Wait(u8);

impl Wait {
    /// Returns the wait as a [`Duration`].
    ///
    /// See the [`Wait`] example.
    #[must_use]
    pub const fn duration(self) -> Duration {
        Duration::from_millis(self.get() as u64 * 100)
    }

    /// Returns `deadline` moved later by this wait (M2-103 §12.2.1).
    ///
    /// `None` (never) stays `None`, and so does a deadline past the largest [`Instant`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::timeout::Wait;
    /// use tutti_ump::Instant;
    ///
    /// let wait = Wait::new(5).unwrap(); // half a second
    /// let later = wait.extended(Some(Instant::from_micros(1_000_000)));
    /// assert_eq!(later, Some(Instant::from_micros(1_500_000)));
    /// assert_eq!(wait.extended(None), None);
    /// ```
    #[must_use]
    pub fn extended(self, deadline: Option<Instant>) -> Option<Instant> {
        deadline.and_then(|at| at.checked_add(self.duration()))
    }
}

/// Returns `true` once `now` has reached `deadline`. A `None` deadline is never reached.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::timeout::has_passed;
/// use tutti_ump::Instant;
///
/// let deadline = Some(Instant::from_micros(10));
/// assert!(!has_passed(deadline, Instant::from_micros(9)));
/// assert!(has_passed(deadline, Instant::from_micros(10)));
/// assert!(!has_passed(None, Instant::from_micros(10)));
/// ```
#[must_use]
pub fn has_passed(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_some_and(|at| now >= at)
}

/// Returns the sooner of two deadlines, with `None` meaning never.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::timeout::earlier;
/// use tutti_ump::Instant;
///
/// let soon = Some(Instant::from_micros(1));
/// let late = Some(Instant::from_micros(2));
/// assert_eq!(earlier(late, soon), soon);
/// assert_eq!(earlier(None, late), late);
/// ```
#[must_use]
pub fn earlier(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests;
