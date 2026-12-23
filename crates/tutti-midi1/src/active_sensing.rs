//! Active Sensing (MIDI 1.0 Detailed Specification, p. 32): a transmitter that sends `FEH`
//! leaves no more than 300 ms between messages, and a receiver that has had one and then
//! hears nothing for over 330 ms takes the cable to be disconnected.
//!
//! [`Monitor`] is that receiver's rule for one input. It reads no clock and waits for
//! nothing: the caller gives it each message's time, calls it back at its
//! [`deadline`](Monitor::deadline), and, when it answers that the time passed, turns off all
//! voices and returns to normal operation (`turn_voices_off` of the
//! `receiver` feature's receivers).
//!
//! # Examples
//!
//! ```
//! use core::time::Duration;
//! use tutti_midi1::Instant;
//! use tutti_midi1::active_sensing::Monitor;
//!
//! let mut monitor = Monitor::new();
//! let start = Instant::from_micros(0);
//! // Until an FEH arrives nothing is expected.
//! assert!(!monitor.receive_other(start));
//! assert_eq!(monitor.deadline(), None);
//!
//! assert!(!monitor.receive_active_sensing(start));
//! let deadline = monitor.deadline().unwrap();
//! assert!(!monitor.on_timeout(start + Duration::from_millis(330)));
//! assert!(monitor.on_timeout(deadline), "turn off all voices");
//! assert_eq!(monitor.deadline(), None);
//! ```

use core::time::Duration;

use crate::Instant;

/// The longest silence a receiver allows after an Active Sensing (`FEH`): the specification
/// has transmitters send within 270 ms and receivers judge at over 330 ms (p. 32).
pub const TIMEOUT: Duration = Duration::from_millis(330);

/// The Active Sensing state of one input. See the module docs.
///
/// Every method that answers `true` says that the input was silent for longer than
/// [`TIMEOUT`]: the receiver turns off all voices, before it acts on the message that brought
/// the answer. The monitor is then as new, expecting nothing until the next `FEH`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Monitor {
    /// The first instant at which the silence is over [`TIMEOUT`].
    deadline: Option<Instant>,
}

impl Monitor {
    /// A monitor that has had no Active Sensing.
    #[must_use]
    pub const fn new() -> Self {
        Self { deadline: None }
    }

    /// An Active Sensing (`FEH`) arrived at `now`: from here a message is expected within
    /// [`TIMEOUT`].
    #[must_use = "a timed out input turns off all voices"]
    pub fn receive_active_sensing(&mut self, now: Instant) -> bool {
        let timed_out = self.on_timeout(now);
        self.deadline = Some(deadline_after(now));
        timed_out
    }

    /// Any other message, or byte of one, arrived at `now`.
    #[must_use = "a timed out input turns off all voices"]
    pub fn receive_other(&mut self, now: Instant) -> bool {
        let timed_out = self.on_timeout(now);
        if self.deadline.is_some() {
            self.deadline = Some(deadline_after(now));
        }
        timed_out
    }

    /// When to call [`on_timeout`](Self::on_timeout), if nothing arrives before. `None` while
    /// nothing is expected.
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Whether the silence has passed [`TIMEOUT`] at `now`. It answers `true` once.
    #[must_use = "a timed out input turns off all voices"]
    pub fn on_timeout(&mut self, now: Instant) -> bool {
        let timed_out = self.deadline.is_some_and(|deadline| now >= deadline);
        if timed_out {
            self.deadline = None;
        }
        timed_out
    }
}

/// The first instant more than [`TIMEOUT`] after `now`, or the last there is.
fn deadline_after(now: Instant) -> Instant {
    const OVER: Duration = TIMEOUT.saturating_add(Duration::from_micros(1));
    now.checked_add(OVER)
        .unwrap_or(Instant::from_micros(u64::MAX))
}

#[cfg(test)]
mod tests;
