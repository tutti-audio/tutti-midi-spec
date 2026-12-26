//! Noticing that a cable was pulled, with MIDI's Active Sensing message.
//!
//! A device that sends Active Sensing (byte `FEH`) promises never to be silent for long. When the
//! silence passes [`TIMEOUT`], the connection is taken to be lost. This is MIDI 1.0 Detailed
//! Specification, p. 32: transmitters leave at most 300 ms between messages, receivers judge at
//! over 330 ms.
//!
//! [`Monitor`] is that rule for one input. It reads no clock: you give it each message's time.
//! When it answers `true`, turn off all voices and return to normal operation
//! (`turn_voices_off` of the `receiver` feature's receiver).
//!
//! # Examples
//!
//! One input, followed through a silence:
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

mod sender;

use core::time::Duration;

use crate::Instant;

pub use sender::{INTERVAL, Sender};

/// The longest silence allowed after an Active Sensing message: 330 ms.
///
/// The specification has transmitters send within 270 ms and receivers judge at over 330 ms (p.
/// 32).
pub const TIMEOUT: Duration = Duration::from_millis(330);

/// The Active Sensing state of one input.
///
/// Every method that returns `true` says the input was silent for longer than [`TIMEOUT`]. Turn off
/// all voices before acting on the message that brought the answer. The monitor is then as new, and
/// expects nothing until the next `FEH`.
///
/// See the [module page](self) for an example.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Monitor {
    /// The first instant at which the silence is over [`TIMEOUT`].
    deadline: Option<Instant>,
}

impl Monitor {
    /// Creates a monitor that has had no Active Sensing.
    ///
    /// See the [module page](self) for an example.
    #[must_use]
    pub const fn new() -> Self {
        Self { deadline: None }
    }

    /// Records an Active Sensing (`FEH`) that arrived at `now`.
    ///
    /// From here on, a message is expected within [`TIMEOUT`]. Returns `true` if the silence before
    /// this message was already too long.
    ///
    /// # Examples
    ///
    /// A second `FEH` that comes too late:
    ///
    /// ```
    /// use core::time::Duration;
    /// use tutti_midi1::{Instant, active_sensing::Monitor};
    ///
    /// let mut monitor = Monitor::new();
    /// let start = Instant::from_micros(0);
    /// assert!(!monitor.receive_active_sensing(start));
    /// assert!(monitor.receive_active_sensing(start + Duration::from_secs(1)));
    /// ```
    #[must_use = "a timed out input turns off all voices"]
    pub fn receive_active_sensing(&mut self, now: Instant) -> bool {
        let timed_out = self.on_timeout(now);
        self.deadline = Some(deadline_after(now));
        timed_out
    }

    /// Records any other message, or byte of one, that arrived at `now`.
    ///
    /// It pushes the deadline back. Returns `true` if the silence before it was too long.
    ///
    /// # Examples
    ///
    /// Each message buys another 330 ms:
    ///
    /// ```
    /// use core::time::Duration;
    /// use tutti_midi1::{Instant, active_sensing::Monitor};
    ///
    /// let mut monitor = Monitor::new();
    /// let ms = |n| Instant::from_micros(0) + Duration::from_millis(n);
    /// assert!(!monitor.receive_active_sensing(ms(0)));
    /// assert!(!monitor.receive_other(ms(300)));
    /// assert!(!monitor.on_timeout(ms(600)));
    /// ```
    #[must_use = "a timed out input turns off all voices"]
    pub fn receive_other(&mut self, now: Instant) -> bool {
        let timed_out = self.on_timeout(now);
        if self.deadline.is_some() {
            self.deadline = Some(deadline_after(now));
        }
        timed_out
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout) if nothing arrives first.
    ///
    /// It is `None` while nothing is expected.
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Returns `true` if the silence has passed [`TIMEOUT`] at `now`.
    ///
    /// It answers `true` once. See the [module page](self) for an example.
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
