//! A point in time on the caller's clock.

use core::ops::{Add, AddAssign, Sub, SubAssign};
use core::time::Duration;

/// A point in time on the caller's clock, as microseconds since an origin the caller chooses.
///
/// A library reads no clock, so every machine that waits takes the `now` it is asked at
/// as an `Instant`, and answers its `deadline()` as one. Instants taken from one origin
/// compare, subtract and add; instants from two origins do not, and nothing detects the
/// mix. A [`Duration`] is the span between two instants.
///
/// The app builds an instant at its edge from whatever clock it owns. With a monotonic
/// `std::time::Instant` read once as `origin`:
/// `Instant::from_micros(now.duration_since(origin).as_micros() as u64)`. No adapter is
/// shipped.
///
/// The resolution is one microsecond. A [`Duration`] added to or taken from an instant is
/// rounded up to whole microseconds, so an instant a span away is never nearer than the
/// span: a deadline is never earlier than the timeout it was set from. A span between two
/// instants is whole microseconds.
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
    /// The instant `micros` microseconds after the origin.
    #[must_use]
    pub const fn from_micros(micros: u64) -> Self {
        Self(micros)
    }

    /// Microseconds since the origin.
    #[must_use]
    pub const fn as_micros(self) -> u64 {
        self.0
    }

    /// This instant `span` later, or `None` when it passes `u64::MAX` microseconds.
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

    /// This instant `span` earlier, or `None` when it passes the origin.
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

    /// The span from `earlier` to this instant, or `None` when `earlier` is later.
    #[must_use]
    pub const fn checked_duration_since(self, earlier: Self) -> Option<Duration> {
        match self.0.checked_sub(earlier.0) {
            Some(micros) => Some(Duration::from_micros(micros)),
            None => None,
        }
    }

    /// The span from `earlier` to this instant, zero when `earlier` is later.
    #[must_use]
    pub const fn saturating_duration_since(self, earlier: Self) -> Duration {
        match self.checked_duration_since(earlier) {
            Some(span) => span,
            None => Duration::ZERO,
        }
    }

    /// The span from `earlier` to this instant, zero when `earlier` is later (as
    /// `std::time::Instant::duration_since` does).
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
