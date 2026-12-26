//! Keeping other devices in time: the sending side of MIDI Clock.
//!
//! A device that keeps others in time sends a *Timing Clock* 24 times each quarter note, with
//! Start, Stop, Continue and Song Position Pointer to say where in the song it is. A *MIDI
//! beat*, the unit of a Song Position Pointer, is a sixteenth note: six clocks.
//!
//! - [`Sequence`] has the rules, driven by the positions your transport has: play, also
//!   for a seek or a loop wrap, stop, and each line as playback reaches it. It never reads
//!   a clock.
//! - [`Master`] is a `Sequence` that keeps its own time at a tempo, for a program that has no
//!   transport.
//!
//! To follow another device's clock, see [`transport`](crate::transport).
//!
//! # Examples
//!
//! Playback from the second beat of the song:
//!
//! ```
//! use tutti_midi1::clock::Sequence;
//! use tutti_midi1::system::{Common, Message, RealTime};
//! use tutti_midi1::{Instant, U14};
//! use tutti_units::{Beat, BeatDuration};
//!
//! let mut sequence = Sequence::new();
//! let mut sent = Vec::new();
//! let now = Instant::from_micros(0);
//! sequence.play(Beat::new(1.0), BeatDuration::ZERO, now, |message| { sent.push(message); true }).unwrap();
//! let pointer = Common::SongPositionPointer(U14::new(4).unwrap());
//! assert_eq!(sent, [Message::Common(pointer), Message::RealTime(RealTime::Continue)]);
//! // The first clock is at that beat, at least 1 ms later.
//! assert_eq!(sequence.next_clock(Beat::new(1.0), BeatDuration::ZERO), Some(Beat::new(1.0)));
//! assert_eq!(sequence.earliest_from(now), Instant::from_micros(1_000));
//! ```

mod master;

pub use master::Master;

use core::time::Duration;

use tutti_units::{Beat, BeatDuration, Losses, Real};

use crate::system::{Common, Message, RealTime};
use crate::{Instant, U7, U14};

/// The least time between Start or Continue and the first clock: 1 ms (MIDI 1.0 Detailed
/// Specification p. 30).
pub const START_GAP: Duration = Duration::from_millis(1);

const CLOCKS_PER_QUARTER: u64 = Message::TIMING_CLOCKS_PER_QUARTER_NOTE as u64;
const CLOCKS_PER_MIDI_BEAT: u64 = 6;

/// Why a [`Sequence`] or a [`Master`] did not do what was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum SendError {
    /// A Song Position Pointer or Song Select is only sent while not playing
    /// (MIDI 1.0 p. 29).
    #[error("not sent while playing")]
    Playing,
    /// The output refused a message. Ask again; a Stop that was refused is kept and goes
    /// first.
    #[error("the output refused the message")]
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Stopped,
    Rolling,
    /// Playing where no Song Position Pointer reaches, so the receivers were told nothing.
    Unplaced,
}

/// What a sending device says about where it plays.
///
/// Every message goes to the `emit` you pass, which returns whether the output took it.
///
/// - A refused Stop is kept, and goes before anything else: at [`flush`](Self::flush) or the
///   next call.
/// - A refused Start, Continue or pointer leaves the sequence stopped. Play again, from where
///   playback is by then.
/// - A refused clock is lost, and the receivers are set right on the next quarter note.
///
/// # Positions
///
/// Positions that you read on a grid, such as one for each audio frame, seldom fall on a line.
/// Give [`play`](Self::play) and [`next_clock`](Self::next_clock) the grid's `step` in beats: a
/// line less than one step behind the position counts as on it. Give [`BeatDuration::ZERO`]
/// for exact positions.
///
/// Give [`next_clock`](Self::next_clock) the position of your transport, and
/// [`send_clock`](Self::send_clock) the line it returned once playback is there, no earlier than
/// [`earliest_from`](Self::earliest_from). Clocks are counted from beat 0 of the song, whatever the
/// meter.
///
/// - [`play`](Self::play) from beat 0 sends a Start; from anywhere else a Song Position
///   Pointer and a Continue. A position between sixteenths names the next sixteenth, and
///   clocks start when playback reaches it, so a receiver stays in phase.
/// - While it plays, `play` is a jump: a Stop first.
/// - A receiver follows by counting clocks, so a clock it does not get leaves it behind. When
///   a line is passed over, on the next quarter note the sequence sends Stop, a pointer to
///   that line and Continue.
///
/// # Examples
///
/// See the [module](self) docs.
#[derive(Clone, Debug)]
pub struct Sequence {
    state: State,
    /// The number of the next clock line from the start of the song.
    next: u64,
    /// The line the receivers will take the next clock for.
    receiver_next: u64,
    /// Whether the first clock after a Start or Continue is still to come.
    first_clock_due: bool,
    earliest: Instant,
    /// A Stop the output refused.
    stop_due: bool,
    refused: Losses,
    unplaced: Losses,
}

impl Default for Sequence {
    fn default() -> Self {
        Self::new()
    }
}

impl Sequence {
    /// Creates a stopped sequence at beat 0.
    ///
    /// See the [module](self) docs for an example.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: State::Stopped,
            next: 0,
            receiver_next: 0,
            first_clock_due: false,
            earliest: Instant::from_micros(0),
            stop_due: false,
            refused: Losses::ZERO,
            unplaced: Losses::ZERO,
        }
    }

    /// Returns whether it plays.
    ///
    /// # Examples
    ///
    /// ```
    /// assert!(!tutti_midi1::clock::Sequence::new().is_playing());
    /// ```
    #[must_use]
    pub const fn is_playing(&self) -> bool {
        !matches!(self.state, State::Stopped)
    }

    /// Returns how many messages the output refused.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_midi1::clock::Sequence::new().refused(), tutti_units::Losses::ZERO);
    /// ```
    #[must_use]
    pub const fn refused(&self) -> Losses {
        self.refused
    }

    /// Returns how many times play started past the last position a Song Position Pointer
    /// names, 16 383 sixteenths. Nothing is sent then until a jump or a stop.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_midi1::clock::Sequence::new().unplaced(), tutti_units::Losses::ZERO);
    /// ```
    #[must_use]
    pub const fn unplaced(&self) -> Losses {
        self.unplaced
    }

    /// Returns the position [`resume`](Self::resume) plays from: the line after the last clock.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Beat;
    ///
    /// assert_eq!(tutti_midi1::clock::Sequence::new().position(), Beat::new(0.0));
    /// ```
    #[must_use]
    pub fn position(&self) -> Beat {
        clock_beat(self.receiver_next)
    }

    /// Plays from `from`, at the instant `now`. While it plays this is a jump, for a seek or a
    /// loop wrap: Stop, then the new place.
    ///
    /// A position before beat 0 starts from the beginning.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::Refused`] when the output refused a message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::Instant;
    /// use tutti_midi1::clock::Sequence;
    /// use tutti_units::{Beat, BeatDuration};
    ///
    /// let mut count = 0;
    /// let mut sequence = Sequence::new();
    /// let now = Instant::from_micros(0);
    /// sequence.play(Beat::new(0.0), BeatDuration::ZERO, now, |_| true).unwrap();
    /// // Stop, Song Position Pointer, Continue.
    /// sequence.play(Beat::new(8.0), BeatDuration::ZERO, now, |_| { count += 1; true }).unwrap();
    /// assert_eq!(count, 3);
    /// ```
    pub fn play(
        &mut self,
        from: Beat,
        step: BeatDuration,
        now: Instant,
        mut emit: impl FnMut(Message) -> bool,
    ) -> Result<(), SendError> {
        self.stop(&mut emit);
        if self.stop_due {
            return Err(SendError::Refused);
        }
        self.locate_and_start(first_line(from, step), now, &mut emit)
    }

    /// Plays on from where [`stop`](Self::stop) left the receivers, with a Continue alone.
    /// While it plays it does nothing.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::Refused`] when the output refused a message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::clock::Sequence;
    /// use tutti_midi1::system::{Message, RealTime};
    /// use tutti_midi1::Instant;
    ///
    /// let mut sent = Vec::new();
    /// let mut sequence = Sequence::new();
    /// let now = Instant::from_micros(0);
    /// sequence.resume(now, |message| { sent.push(message); true }).unwrap();
    /// assert_eq!(sent, [Message::RealTime(RealTime::Continue)]);
    /// ```
    pub fn resume(
        &mut self,
        now: Instant,
        mut emit: impl FnMut(Message) -> bool,
    ) -> Result<(), SendError> {
        if self.is_playing() {
            return Ok(());
        }
        if !self.flush(&mut emit) {
            return Err(SendError::Refused);
        }
        self.next = self.receiver_next;
        self.start_playing(Message::RealTime(RealTime::Continue), now, &mut emit)
    }

    /// Stops, sending Stop at once if the receivers were told to play.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::clock::Sequence;
    ///
    /// let mut count = 0;
    /// Sequence::new().stop(|_| { count += 1; true });
    /// assert_eq!(count, 0, "it does not play");
    /// ```
    pub fn stop(&mut self, mut emit: impl FnMut(Message) -> bool) {
        if self.state == State::Rolling {
            self.stop_due = true;
        }
        self.state = State::Stopped;
        self.first_clock_due = false;
        self.flush(&mut emit);
    }

    /// Returns the Stop that the receivers still wait for: one while they were told to play, a
    /// refused one included. It changes nothing, for a sender that goes away.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::Instant;
    /// use tutti_midi1::clock::Sequence;
    /// use tutti_units::{Beat, BeatDuration};
    ///
    /// let mut sequence = Sequence::new();
    /// assert_eq!(sequence.final_stop(), None);
    /// sequence.play(Beat::new(0.0), BeatDuration::ZERO, Instant::from_micros(0), |_| true).unwrap();
    /// assert!(sequence.final_stop().is_some());
    /// ```
    #[must_use]
    pub fn final_stop(&self) -> Option<Message> {
        (self.state == State::Rolling || self.stop_due).then_some(Message::RealTime(RealTime::Stop))
    }

    /// Points stopped receivers at the sixteenth at or after `to`, with a Song Position
    /// Pointer, so that they can get there before the next [`resume`](Self::resume).
    ///
    /// # Errors
    ///
    /// Returns [`SendError::Playing`] while playing, and [`SendError::Refused`] when the output
    /// refused a message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::clock::{SendError, Sequence};
    /// use tutti_midi1::Instant;
    /// use tutti_units::Beat;
    ///
    /// let mut sequence = Sequence::new();
    /// assert_eq!(sequence.locate(Beat::new(2.0), |_| true), Ok(()));
    /// assert_eq!(sequence.position(), Beat::new(2.0));
    /// sequence.resume(Instant::from_micros(0), |_| true).unwrap();
    /// assert_eq!(sequence.locate(Beat::new(4.0), |_| true), Err(SendError::Playing));
    /// ```
    pub fn locate(
        &mut self,
        to: Beat,
        mut emit: impl FnMut(Message) -> bool,
    ) -> Result<(), SendError> {
        if self.is_playing() {
            return Err(SendError::Playing);
        }
        if !self.flush(&mut emit) {
            return Err(SendError::Refused);
        }
        let line = next_sixteenth(line_at_or_after(to));
        let Some(pointer) = Message::song_position(clock_beat(line)) else {
            self.unplaced += Losses::refused(1);
            return Ok(());
        };
        self.emit_or_count(
            Message::Common(Common::SongPositionPointer(pointer)),
            &mut emit,
        )?;
        self.receiver_next = line;
        self.next = line;
        Ok(())
    }

    /// Chooses the song the next Start plays, with a Song Select.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::Playing`] while playing, and [`SendError::Refused`] when the output
    /// refused a message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::clock::Sequence;
    /// use tutti_midi1::U7;
    ///
    /// let song = U7::new(2).unwrap();
    /// assert_eq!(Sequence::new().select(song, |_| true), Ok(()));
    /// ```
    pub fn select(
        &mut self,
        song: U7,
        mut emit: impl FnMut(Message) -> bool,
    ) -> Result<(), SendError> {
        if self.is_playing() {
            return Err(SendError::Playing);
        }
        if !self.flush(&mut emit) {
            return Err(SendError::Refused);
        }
        self.emit_or_count(Message::Common(Common::SongSelect(song)), &mut emit)
    }

    /// Sends a Stop the output refused. Returns `false` while it still waits.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::clock::Sequence;
    /// use tutti_midi1::Instant;
    /// use tutti_units::{Beat, BeatDuration};
    ///
    /// let mut sequence = Sequence::new();
    /// sequence.play(Beat::new(0.0), BeatDuration::ZERO, Instant::from_micros(0), |_| true).unwrap();
    /// sequence.stop(|_| false);
    /// assert!(!sequence.flush(|_| false));
    /// assert!(sequence.flush(|_| true));
    /// ```
    pub fn flush(&mut self, mut emit: impl FnMut(Message) -> bool) -> bool {
        if self.stop_due
            && self
                .emit_or_count(Message::RealTime(RealTime::Stop), &mut emit)
                .is_ok()
        {
            self.stop_due = false;
        }
        !self.stop_due
    }

    /// Returns the next line a clock is due at, given that playback is at `position`, or
    /// `None` while stopped.
    ///
    /// It changes what [`send_clock`](Self::send_clock) sends when `position` went back by more
    /// than a quarter note with no jump, as a new tempo can make it: the count starts again there.
    /// A shorter move back is waited out.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::clock::Sequence;
    /// use tutti_midi1::Instant;
    /// use tutti_units::{Beat, BeatDuration};
    ///
    /// let mut sequence = Sequence::new();
    /// let now = Instant::from_micros(0);
    /// sequence.play(Beat::new(0.0), BeatDuration::ZERO, now, |_| true);
    /// let line = sequence.next_clock(Beat::new(0.0), BeatDuration::ZERO).unwrap();
    /// sequence.send_clock(line, now, |_| true);
    /// // The next line is a 24th of a beat on.
    /// assert_eq!(sequence.next_clock(line, BeatDuration::ZERO), Some(Beat::new(1.0 / 24.0)));
    /// ```
    pub fn next_clock(&mut self, position: Beat, step: BeatDuration) -> Option<Beat> {
        if self.state != State::Rolling {
            return None;
        }
        // The first clock of a start is due however far playback is past it.
        if self.first_clock_due {
            return Some(clock_beat(self.next));
        }
        let at_or_after = first_line(position, step);
        if at_or_after < self.next
            && (self.receiver_next != self.next || self.next - at_or_after > CLOCKS_PER_QUARTER)
        {
            self.next = at_or_after;
        }
        Some(clock_beat(self.next.max(at_or_after)))
    }

    /// Sends what is due as playback reaches `line`, the value [`next_clock`](Self::next_clock)
    /// gave: its Timing Clock, or, on a quarter note where the receivers are out of step, the
    /// Stop, pointer and Continue that set them right. The clock of that line then comes next.
    ///
    /// # Examples
    ///
    /// See [the module](self#examples).
    pub fn send_clock(&mut self, line: Beat, now: Instant, mut emit: impl FnMut(Message) -> bool) {
        if self.state != State::Rolling {
            return;
        }
        let number = line_at_or_after(line);
        if !self.first_clock_due
            && number.is_multiple_of(CLOCKS_PER_QUARTER)
            && self.receiver_next != number
        {
            // A refusal is counted, and the next call to play tries again.
            let _ = self.play(line, BeatDuration::ZERO, now, emit);
            return;
        }
        self.next = number + 1;
        self.first_clock_due = false;
        if emit(Message::RealTime(RealTime::TimingClock)) {
            self.receiver_next += 1;
        } else {
            self.refused += Losses::refused(1);
        }
    }

    /// Returns the instant a clock due at `at` may go: `at`, or [`START_GAP`] after the latest
    /// Start or Continue if that is later.
    ///
    /// # Examples
    ///
    /// See [the module](self#examples).
    #[must_use]
    pub fn earliest_from(&self, at: Instant) -> Instant {
        at.max(self.earliest)
    }

    fn emit_or_count(
        &mut self,
        message: Message,
        emit: &mut dyn FnMut(Message) -> bool,
    ) -> Result<(), SendError> {
        if emit(message) {
            return Ok(());
        }
        self.refused += Losses::refused(1);
        Err(SendError::Refused)
    }

    fn start_playing(
        &mut self,
        message: Message,
        now: Instant,
        emit: &mut dyn FnMut(Message) -> bool,
    ) -> Result<(), SendError> {
        self.emit_or_count(message, emit)?;
        self.state = State::Rolling;
        self.first_clock_due = true;
        self.earliest = now.checked_add(START_GAP).unwrap_or(now);
        Ok(())
    }

    fn locate_and_start(
        &mut self,
        first: u64,
        now: Instant,
        emit: &mut dyn FnMut(Message) -> bool,
    ) -> Result<(), SendError> {
        let line = next_sixteenth(first);
        let Some(pointer) = Message::song_position(clock_beat(line)) else {
            self.state = State::Unplaced;
            self.unplaced += Losses::refused(1);
            return Ok(());
        };
        if line == 0 {
            self.start_playing(Message::RealTime(RealTime::Start), now, emit)?;
        } else {
            self.emit_or_count(Message::Common(Common::SongPositionPointer(pointer)), emit)?;
            self.start_playing(Message::RealTime(RealTime::Continue), now, emit)?;
        }
        self.next = line;
        self.receiver_next = line;
        Ok(())
    }
}

/// The beat of clock line `number`.
fn clock_beat(number: u64) -> Beat {
    Beat::new(number as f64 / CLOCKS_PER_QUARTER as f64)
}

/// The number of the first clock line at or after `beat`, 0 before the song.
fn line_at_or_after(beat: Beat) -> u64 {
    // A position a rounding error past a line is on it.
    Real::ceil(beat.get() * CLOCKS_PER_QUARTER as f64 - 1e-6).max(0.0) as u64
}

/// The first line that is on `position` or after it, for a caller whose positions come `step`
/// apart: a line less than one step behind the position is on it. A step of zero is for a
/// position that is exact.
fn first_line(position: Beat, step: BeatDuration) -> u64 {
    if step.get() <= 0.0 {
        return line_at_or_after(position);
    }
    let per_beat = CLOCKS_PER_QUARTER as f64;
    // The millionth of a step is room for a rounding error of a line one whole step behind.
    let behind = (position.get() - step.get() * (1.0 - 1e-6)) * per_beat;
    (Real::floor(behind) + 1.0).max(0.0) as u64
}

/// The first line from `line` on that a Song Position Pointer can name.
fn next_sixteenth(line: u64) -> u64 {
    line.div_ceil(CLOCKS_PER_MIDI_BEAT) * CLOCKS_PER_MIDI_BEAT
}

impl Message {
    /// Returns the beat a Song Position Pointer of `position` sixteenths names, the inverse of
    /// [`song_position`](Self::song_position).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U14;
    /// use tutti_midi1::system::Message;
    /// use tutti_units::Beat;
    ///
    /// let pointer = U14::new(6).unwrap();
    /// assert_eq!(Message::song_position_beat(pointer), Beat::new(1.5));
    /// assert_eq!(Message::song_position(Beat::new(1.5)), Some(pointer));
    /// ```
    #[must_use]
    pub fn song_position_beat(position: U14) -> Beat {
        clock_beat(u64::from(position.get()) * CLOCKS_PER_MIDI_BEAT)
    }
}

#[cfg(test)]
mod tests;
