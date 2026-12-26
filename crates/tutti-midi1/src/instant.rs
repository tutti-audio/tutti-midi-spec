//! A point in time, without a clock.

use core::ops::{Add, AddAssign, Sub, SubAssign};
use core::time::Duration;

/// A point in time, as a number of microseconds after a starting point you choose.
///
/// It reads no clock and has no `now`. Types that wait for a reply or a timeout take the current
/// time as an argument, and tell you the `Instant` to call them again.
///
/// Compare only instants measured from the same origin: mixing origins is not detected.
/// `tutti-ump` re-exports the type.
///
/// # Examples
///
/// Making instants from a monotonic `std` clock, read once as the origin:
///
/// ```
/// use std::time::Instant as StdInstant;
/// use tutti_midi1::Instant;
///
/// let origin = StdInstant::now();
/// let now = Instant::from_micros(origin.elapsed().as_micros() as u64);
/// let later = now + core::time::Duration::from_millis(1);
/// assert!(later > now);
/// ```
///
/// Subtracting gives a [`Duration`], and zero when the order is wrong:
///
/// ```
/// use core::time::Duration;
/// use tutti_midi1::Instant;
///
/// let start = Instant::from_micros(1_000);
/// let end = start + Duration::from_millis(5);
/// assert_eq!(end - start, Duration::from_millis(5));
/// assert_eq!(start.duration_since(end), Duration::ZERO);
/// ```
///
/// # Resolution
///
/// The resolution is one microsecond. A [`Duration`] added or subtracted is rounded up to whole
/// microseconds, so a deadline is never earlier than its timeout.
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
    /// use tutti_midi1::Instant;
    ///
    /// assert_eq!(Instant::from_micros(1_500).as_micros(), 1_500);
    /// ```
    #[must_use]
    pub const fn from_micros(micros: u64) -> Self {
        Self(micros)
    }

    /// Returns the number of microseconds since the origin.
    ///
    /// See [`Instant::from_micros`](Self::from_micros) for an example.
    #[must_use]
    pub const fn as_micros(self) -> u64 {
        self.0
    }

    /// Returns this instant plus `span`, or `None` if it would pass `u64::MAX` microseconds.
    ///
    /// `span` is rounded up to whole microseconds.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::time::Duration;
    /// use tutti_midi1::Instant;
    ///
    /// let zero = Instant::from_micros(0);
    /// assert_eq!(zero.checked_add(Duration::from_nanos(1)), Some(Instant::from_micros(1)));
    /// assert_eq!(Instant::from_micros(u64::MAX).checked_add(Duration::from_micros(1)), None);
    /// ```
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

    /// Returns this instant minus `span`, or `None` if that is before the origin.
    ///
    /// `span` is rounded up to whole microseconds.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::time::Duration;
    /// use tutti_midi1::Instant;
    ///
    /// let five = Instant::from_micros(5);
    /// assert_eq!(five.checked_sub(Duration::from_micros(2)), Some(Instant::from_micros(3)));
    /// assert_eq!(five.checked_sub(Duration::from_micros(6)), None);
    /// ```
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

    /// Returns the time from `earlier` to this instant, or `None` if `earlier` is later.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::time::Duration;
    /// use tutti_midi1::Instant;
    ///
    /// let (a, b) = (Instant::from_micros(10), Instant::from_micros(25));
    /// assert_eq!(b.checked_duration_since(a), Some(Duration::from_micros(15)));
    /// assert_eq!(a.checked_duration_since(b), None);
    /// // The saturating form gives zero instead.
    /// assert_eq!(a.saturating_duration_since(b), Duration::ZERO);
    /// ```
    #[must_use]
    pub const fn checked_duration_since(self, earlier: Self) -> Option<Duration> {
        match self.0.checked_sub(earlier.0) {
            Some(micros) => Some(Duration::from_micros(micros)),
            None => None,
        }
    }

    /// Returns the time from `earlier` to this instant, or zero if `earlier` is later.
    ///
    /// See [`checked_duration_since`](Self::checked_duration_since) for an example.
    #[must_use]
    pub const fn saturating_duration_since(self, earlier: Self) -> Duration {
        match self.checked_duration_since(earlier) {
            Some(span) => span,
            None => Duration::ZERO,
        }
    }

    /// Returns the time from `earlier` to this instant, or zero if `earlier` is later.
    ///
    /// It is [`saturating_duration_since`](Self::saturating_duration_since), and does not panic.
    ///
    /// See [`Instant`](Instant#examples) for an example.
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
