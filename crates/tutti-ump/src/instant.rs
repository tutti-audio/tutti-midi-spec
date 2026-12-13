//! A point in time, without a clock.

use core::ops::{Add, AddAssign, Sub, SubAssign};
use core::time::Duration;

/// A point in time, measured in microseconds from an origin you choose.
///
/// M2-104 section 7.2.2 (JR Timestamps) and section 7.2.3 (Delta Clockstamp) count time in ticks; an `Instant` is a point in
/// microseconds, the unit this crate's timeouts use.
///
/// `Instant` does not read a clock, and there is no `Instant::now`. Types in this
/// crate that wait for something, such as a reply or a timeout, take the current
/// time as an argument instead, and report when they next need to be called back as
/// an `Instant`. You create instants from whatever clock your program uses.
///
/// Instants are only meaningful relative to one another: compare or subtract only
/// instants measured from the same origin. Mixing origins is not detected. A
/// [`Duration`] is the span between two instants.
///
/// The resolution is one microsecond. Adding a [`Duration`] to an instant, or
/// subtracting one, rounds it up to whole microseconds, so a deadline is never earlier
/// than the timeout it was set from. A span between two instants is whole microseconds.
///
/// # Examples
///
/// Making instants from a monotonic `std::time::Instant`, read once as the origin:
///
/// ```
/// use std::time::Instant as StdInstant;
/// use tutti_ump::Instant;
///
/// let origin = StdInstant::now();
/// let now = Instant::from_micros(origin.elapsed().as_micros() as u64);
/// let later = now + core::time::Duration::from_millis(1);
/// assert!(later > now);
/// ```
///
/// ```
/// use core::time::Duration;
/// use tutti_ump::Instant;
///
/// let start = Instant::from_micros(1_000);
/// let end = start + Duration::from_millis(5);
/// assert_eq!(end - start, Duration::from_millis(5));
/// assert_eq!(start.duration_since(end), Duration::ZERO);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Instant(u64);

impl Instant {
    /// Creates the instant `micros` microseconds after the origin.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Instant;
    ///
    /// assert_eq!(Instant::from_micros(1_500).as_micros(), 1_500);
    /// ```
    #[must_use]
    pub const fn from_micros(micros: u64) -> Self {
        Self(micros)
    }

    /// Returns the number of microseconds since the origin.
    #[must_use]
    pub const fn as_micros(self) -> u64 {
        self.0
    }

    /// Returns `Some(t)` where `t` is this instant plus `span`, rounded up to whole
    /// microseconds, or `None` if it cannot be represented (it would pass `u64::MAX`
    /// microseconds).
    #[must_use]
    pub const fn checked_add(self, span: Duration) -> Option<Self> {
        let Some(micros) = micros(span) else {
            return None;
        };
        match self.0.checked_add(micros) {
            Some(sum) => Some(Self(sum)),
            None => None,
        }
    }

    /// Returns `Some(t)` where `t` is this instant minus `span`, rounded up to whole
    /// microseconds, or `None` if the result would be before the origin.
    #[must_use]
    pub const fn checked_sub(self, span: Duration) -> Option<Self> {
        let Some(micros) = micros(span) else {
            return None;
        };
        match self.0.checked_sub(micros) {
            Some(difference) => Some(Self(difference)),
            None => None,
        }
    }

    /// Returns the amount of time elapsed from `earlier` to this instant, or `None`
    /// if `earlier` is later than this instant.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::time::Duration;
    /// use tutti_ump::Instant;
    ///
    /// let (a, b) = (Instant::from_micros(10), Instant::from_micros(25));
    /// assert_eq!(b.checked_duration_since(a), Some(Duration::from_micros(15)));
    /// assert_eq!(a.checked_duration_since(b), None);
    /// ```
    #[must_use]
    pub const fn checked_duration_since(self, earlier: Self) -> Option<Duration> {
        match self.0.checked_sub(earlier.0) {
            Some(micros) => Some(Duration::from_micros(micros)),
            None => None,
        }
    }

    /// Returns the amount of time elapsed from `earlier` to this instant, or zero if
    /// `earlier` is later than this instant.
    #[must_use]
    pub const fn saturating_duration_since(self, earlier: Self) -> Duration {
        match self.checked_duration_since(earlier) {
            Some(span) => span,
            None => Duration::ZERO,
        }
    }

    /// Returns the amount of time elapsed from `earlier` to this instant, or zero if
    /// `earlier` is later than this instant. It does not panic.
    #[must_use]
    pub const fn duration_since(self, earlier: Self) -> Duration {
        self.saturating_duration_since(earlier)
    }
}

/// A span in whole microseconds, rounded up, or `None` past `u64::MAX`.
const fn micros(span: Duration) -> Option<u64> {
    let micros = span.as_micros() + !span.subsec_nanos().is_multiple_of(1_000) as u128;
    if micros > u64::MAX as u128 {
        None
    } else {
        Some(micros as u64)
    }
}

/// # Panics
///
/// Panics when the sum passes `u64::MAX` microseconds, as `std::time::Instant` does.
impl Add<Duration> for Instant {
    type Output = Self;

    fn add(self, span: Duration) -> Self {
        self.checked_add(span)
            .expect("overflow when adding a duration to an instant")
    }
}

/// # Panics
///
/// Panics when the result is out of range, as [`Add`] does.
impl AddAssign<Duration> for Instant {
    fn add_assign(&mut self, span: Duration) {
        *self = *self + span;
    }
}

/// # Panics
///
/// Panics when the difference passes the origin, as `std::time::Instant` does.
impl Sub<Duration> for Instant {
    type Output = Self;

    fn sub(self, span: Duration) -> Self {
        self.checked_sub(span)
            .expect("overflow when subtracting a duration from an instant")
    }
}

/// # Panics
///
/// Panics when the result is out of range, as [`Sub`] does.
impl SubAssign<Duration> for Instant {
    fn sub_assign(&mut self, span: Duration) {
        *self = *self - span;
    }
}

/// The span between two instants, zero when the right is later.
impl Sub for Instant {
    type Output = Duration;

    fn sub(self, earlier: Self) -> Duration {
        self.duration_since(earlier)
    }
}

#[cfg(test)]
mod tests;
