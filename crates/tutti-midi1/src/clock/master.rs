//! A [`Sequence`] that keeps its own time.

use core::time::Duration;

use tutti_units::{Beat, BeatDuration, Bpm};

use super::{CLOCKS_PER_QUARTER, SendError, Sequence};
use crate::system::{Message, RealTime};
use crate::{Instant, U7};

/// Sends MIDI Clock at a tempo, for a program with no transport of its own.
///
/// Start or resume it, then call [`on_timeout`](Self::on_timeout) each time
/// [`deadline`](Self::deadline) is reached. Instants come from you.
///
/// # Examples
///
/// Start, and the first clock 1 ms later:
///
/// ```
/// use tutti_midi1::Instant;
/// use tutti_midi1::clock::Master;
/// use tutti_midi1::system::{Message, RealTime};
/// use tutti_units::Bpm;
///
/// let mut master = Master::new(Bpm::new(125.0).unwrap());
/// let mut sent = Vec::new();
/// let now = Instant::from_micros(0);
/// master.start(now, |message| { sent.push(message); true }).unwrap();
/// assert_eq!(master.deadline(), Some(Instant::from_micros(1_000)));
/// master.on_timeout(Instant::from_micros(1_000), |message| { sent.push(message); true });
/// assert_eq!(sent.len(), 2);
/// // At 125 beats a minute a clock is 20 ms.
/// assert_eq!(master.deadline(), Some(Instant::from_micros(21_000)));
/// ```
#[derive(Clone, Debug)]
pub struct Master {
    sequence: Sequence,
    tempo: Bpm,
    idle_clocks: bool,
    /// When the next clock is due, before the start gap.
    due: Option<Instant>,
}

impl Master {
    /// Creates a stopped master at `tempo`.
    ///
    /// See [`Master`](Master#examples).
    #[must_use]
    pub const fn new(tempo: Bpm) -> Self {
        Self {
            sequence: Sequence::new(),
            tempo,
            idle_clocks: false,
            due: None,
        }
    }

    /// Returns the rules' state: position, and what was refused.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Bpm;
    /// let master = tutti_midi1::clock::Master::new(Bpm::new(90.0).unwrap());
    /// assert!(!master.sequence().is_playing());
    /// ```
    #[must_use]
    pub const fn sequence(&self) -> &Sequence {
        &self.sequence
    }

    /// Sends clocks while stopped too, at the tempo set then, so receivers keep the tempo
    /// (MIDI 1.0 p. 30).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::Instant;
    /// use tutti_units::Bpm;
    /// let mut master = tutti_midi1::clock::Master::new(Bpm::new(120.0).unwrap());
    /// master.set_idle_clocks(true, Instant::from_micros(7));
    /// assert_eq!(master.deadline(), Some(Instant::from_micros(7)));
    /// ```
    pub fn set_idle_clocks(&mut self, idle: bool, now: Instant) {
        self.idle_clocks = idle;
        if !self.sequence.is_playing() {
            self.due = idle.then_some(now);
        }
    }

    /// Changes the tempo from the next clock on.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Bpm;
    /// let mut master = tutti_midi1::clock::Master::new(Bpm::new(120.0).unwrap());
    /// master.set_tempo(Bpm::new(130.0).unwrap());
    /// ```
    pub fn set_tempo(&mut self, tempo: Bpm) {
        self.tempo = tempo;
    }

    /// Plays from the beginning: Start.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::Refused`] when the output refused a message.
    ///
    /// # Examples
    ///
    /// See [`Master`](Master#examples).
    pub fn start(
        &mut self,
        now: Instant,
        emit: impl FnMut(Message) -> bool,
    ) -> Result<(), SendError> {
        self.sequence
            .play(Beat::new(0.0), BeatDuration::ZERO, now, emit)?;
        self.due = Some(self.sequence.earliest_from(now));
        Ok(())
    }

    /// Plays on from where it stopped or was located: Continue.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::Refused`] when the output refused a message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::Instant;
    /// use tutti_units::Bpm;
    /// let mut master = tutti_midi1::clock::Master::new(Bpm::new(120.0).unwrap());
    /// master.resume(Instant::from_micros(0), |_| true).unwrap();
    /// assert!(master.sequence().is_playing());
    /// ```
    pub fn resume(
        &mut self,
        now: Instant,
        emit: impl FnMut(Message) -> bool,
    ) -> Result<(), SendError> {
        if self.sequence.is_playing() {
            return Ok(());
        }
        self.sequence.resume(now, emit)?;
        self.due = Some(self.sequence.earliest_from(now));
        Ok(())
    }

    /// Stops, sending Stop at once. The position is kept for [`resume`](Self::resume).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Bpm;
    /// let mut master = tutti_midi1::clock::Master::new(Bpm::new(120.0).unwrap());
    /// master.stop(tutti_midi1::Instant::from_micros(0), |_| true);
    /// assert_eq!(master.deadline(), None);
    /// ```
    pub fn stop(&mut self, now: Instant, mut emit: impl FnMut(Message) -> bool) {
        self.sequence.stop(&mut emit);
        self.due = self.idle_clocks.then_some(now);
    }

    /// Points stopped receivers at `to`, to resume there.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::Playing`] while playing, and [`SendError::Refused`] when the output
    /// refused the message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::{Beat, BeatDuration, Bpm};
    /// let mut master = tutti_midi1::clock::Master::new(Bpm::new(120.0).unwrap());
    /// assert_eq!(master.locate(Beat::new(4.0), |_| true), Ok(()));
    /// ```
    pub fn locate(&mut self, to: Beat, emit: impl FnMut(Message) -> bool) -> Result<(), SendError> {
        self.sequence.locate(to, emit)
    }

    /// Chooses the song the next Start plays.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::Playing`] while playing, and [`SendError::Refused`] when the output
    /// refused the message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_units::Bpm;
    /// let mut master = tutti_midi1::clock::Master::new(Bpm::new(120.0).unwrap());
    /// assert_eq!(master.select(U7::MIN, |_| true), Ok(()));
    /// ```
    pub fn select(&mut self, song: U7, emit: impl FnMut(Message) -> bool) -> Result<(), SendError> {
        self.sequence.select(song, emit)
    }

    /// Returns when [`on_timeout`](Self::on_timeout) has something to send, or `None`.
    ///
    /// # Examples
    ///
    /// See [`Master`].
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.due.map(|at| self.sequence.earliest_from(at))
    }

    /// Sends what is due at `now`: one clock at most, so a late caller calls again while
    /// [`deadline`](Self::deadline) is not after `now`.
    ///
    /// # Examples
    ///
    /// See [`Master`](Master#examples).
    pub fn on_timeout(&mut self, now: Instant, mut emit: impl FnMut(Message) -> bool) {
        self.sequence.flush(&mut emit);
        let (Some(due), Some(deadline)) = (self.due, self.deadline()) else {
            return;
        };
        if now < deadline {
            return;
        }
        if self.sequence.is_playing() {
            let position = self.sequence.position();
            if let Some(line) = self.sequence.next_clock(position, BeatDuration::ZERO) {
                self.sequence.send_clock(line, now, &mut emit);
            }
        } else {
            emit(Message::RealTime(RealTime::TimingClock));
        }
        // Spaced from when it was due, so that no lateness adds up.
        self.due = due.checked_add(period(self.tempo));
    }
}

/// The time of one clock at `tempo`, never below a microsecond.
fn period(tempo: Bpm) -> Duration {
    let micros = 60_000_000.0 / (tempo.get() * CLOCKS_PER_QUARTER as f64);
    Duration::from_micros((micros + 0.5).max(1.0) as u64)
}
