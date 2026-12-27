//! Following another device's MIDI Clock: where it is in the song and whether it plays.
//!
//! [`Follower`] reads the System messages of an input. It keeps the song position and says
//! when playback starts, stops and moves. It measures no tempo and reads no clock: how long
//! a tick takes, and when a source has gone silent, are yours, and you tell it with
//! [`mark_lost`](Follower::mark_lost).
//!
//! To send a clock, see [`clock`](crate::clock).
//!
//! # Examples
//!
//! A source pointed at its second beat and continued:
//!
//! ```
//! use tutti_midi1::system::{Common, Message, RealTime};
//! use tutti_midi1::transport::{Event, Follower};
//! use tutti_midi1::U14;
//! use tutti_units::Beat;
//!
//! let mut follower = Follower::new();
//! let pointer = Common::SongPositionPointer(U14::new(4).unwrap());
//! let events: Vec<_> = follower.receive(Message::Common(pointer)).collect();
//! assert_eq!(events, [Event::Locate(Beat::new(1.0))]);
//!
//! // Playback starts on the first clock after Continue, not on Continue.
//! assert_eq!(follower.receive(Message::RealTime(RealTime::Continue)).count(), 0);
//! let events: Vec<_> = follower.receive(Message::RealTime(RealTime::TimingClock)).collect();
//! assert_eq!(events, [Event::Play(Beat::new(1.0))]);
//! ```

use tutti_units::Beat;

use crate::U7;
use crate::system::{Common, Message, RealTime};

const CLOCKS_PER_QUARTER: u64 = Message::TIMING_CLOCKS_PER_QUARTER_NOTE as u64;
const CLOCKS_PER_MIDI_BEAT: u64 = 6;

/// What the next Timing Clock starts playback by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Starting {
    Start,
    Continue,
}

/// What a message said of the source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The source is now at this beat, by a Song Position Pointer or a System Reset.
    Locate(Beat),
    /// The next Start plays this song.
    Song(U7),
    /// Playback starts, at this beat: the first Timing Clock after a Start or Continue.
    Play(Beat),
    /// A further Timing Clock while playing, at this beat.
    Tick(Beat),
    /// Playback stops. A Continue resumes at this beat.
    Stop(Beat),
    /// The source stopped while it was silent ([`Follower::mark_lost`]): where is not known. A
    /// Continue resumes where the silence began.
    StoppedUnheard,
}

/// The events of one message, two at most: a stop that was not heard before a move, or a stop
/// and a locate.
#[derive(Clone, Debug, Default)]
pub struct Events([Option<Event>; 2]);

impl Iterator for Events {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        let first = self.0[0].take();
        if first.is_some() {
            return first;
        }
        self.0[1].take()
    }
}

impl Events {
    fn from_event(event: Event) -> Self {
        Self([Some(event), None])
    }
}

/// A receiver of MIDI Clock, set to follow it or not.
///
/// The rules are those of the MIDI 1.0 Detailed Specification, pages 27 to 33:
///
/// - Start is Song Position 0 and then Continue. Either takes effect on the next Timing Clock.
/// - A Start or Continue while playing, and a Stop while stopped, do nothing.
/// - Stop keeps the position. Clocks while stopped do not move it.
/// - A Song Position Pointer moves the position, and playback joins there plus the clocks
///   counted since.
/// - System Reset stops and returns to 0.
/// - When not set to follow, Song Position Pointer, Song Select and the rest are ignored.
///
/// It allocates nothing.
///
/// # Examples
///
/// See the [module](self) docs.
#[derive(Clone, Debug)]
pub struct Follower {
    follows: bool,
    playing: bool,
    /// The Start or Continue that waits for its first clock.
    starting: Option<Starting>,
    /// Pointers not acted on.
    ignored: u64,
    /// The number of the next clock, from the start of the song.
    next: u64,
    song: Option<U7>,
    /// Where it was when it went silent while playing: it may have stopped unheard there.
    lost: Option<u64>,
}

impl Default for Follower {
    fn default() -> Self {
        Self::new()
    }
}

impl Follower {
    /// Creates a follower that follows, stopped at beat 0.
    ///
    /// See the [module](self) docs for an example.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            follows: true,
            playing: false,
            starting: None,
            ignored: 0,
            next: 0,
            song: None,
            lost: None,
        }
    }

    /// Sets whether it follows the input, the "MIDI sync" setting of a device. When it stops
    /// following, it stops playing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::system::{Message, RealTime};
    /// use tutti_midi1::transport::Follower;
    ///
    /// let mut follower = Follower::new();
    /// follower.set_following(false);
    /// follower.receive(Message::RealTime(RealTime::Start));
    /// follower.receive(Message::RealTime(RealTime::TimingClock));
    /// assert!(!follower.is_playing());
    /// ```
    pub fn set_following(&mut self, follows: bool) {
        self.follows = follows;
        if !follows {
            self.playing = false;
            self.starting = None;
            self.lost = None;
        }
    }

    /// Returns whether the source plays.
    ///
    /// # Examples
    ///
    /// ```
    /// assert!(!tutti_midi1::transport::Follower::new().is_playing());
    /// ```
    #[must_use]
    pub const fn is_playing(&self) -> bool {
        self.playing
    }

    /// Returns the beat of the next Timing Clock: where the source is while playing, and where
    /// a Continue starts while stopped.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Beat;
    ///
    /// assert_eq!(tutti_midi1::transport::Follower::new().position(), Beat::new(0.0));
    /// ```
    #[must_use]
    pub fn position(&self) -> Beat {
        clock_beat(self.next)
    }

    /// Returns the song the latest Song Select chose.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_midi1::transport::Follower::new().song(), None);
    /// ```
    #[must_use]
    pub const fn song(&self) -> Option<U7> {
        self.song
    }

    /// Returns whether a Start or Continue waits for its first Timing Clock, on which a source
    /// may set the phase of its clocks anew.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::system::{Message, RealTime};
    /// use tutti_midi1::transport::Follower;
    ///
    /// let mut follower = Follower::new();
    /// follower.receive(Message::RealTime(RealTime::Start));
    /// assert!(follower.is_starting());
    /// ```
    #[must_use]
    pub const fn is_starting(&self) -> bool {
        self.starting.is_some()
    }

    /// Returns how many Song Position Pointers arrived while the source played, or after a
    /// Start, and were not acted on: a sender may only send one while stopped (MIDI 1.0
    /// p. 29).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::system::{Common, Message, RealTime};
    /// use tutti_midi1::transport::Follower;
    /// use tutti_midi1::U14;
    ///
    /// let mut follower = Follower::new();
    /// follower.receive(Message::RealTime(RealTime::Start));
    /// let pointer = Common::SongPositionPointer(U14::new(4).unwrap());
    /// follower.receive(Message::Common(pointer));
    /// assert_eq!(follower.ignored_pointers(), 1);
    /// ```
    #[must_use]
    pub const fn ignored_pointers(&self) -> u64 {
        self.ignored
    }

    /// Says that the source has gone silent for longer than its clocks can explain.
    ///
    /// It still counts as playing, clocks or not. If it then sends a Start, it is taken; a Continue
    /// or Song Position Pointer shows that it stopped in the silence, and gives
    /// [`Event::StoppedUnheard`] first. Returns whether it was playing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::system::{Message, RealTime};
    /// use tutti_midi1::transport::Follower;
    ///
    /// let mut follower = Follower::new();
    /// follower.receive(Message::RealTime(RealTime::Start));
    /// follower.receive(Message::RealTime(RealTime::TimingClock));
    /// assert!(follower.mark_lost());
    /// ```
    pub fn mark_lost(&mut self) -> bool {
        if self.playing && self.lost.is_none() {
            self.lost = Some(self.next);
        }
        self.playing
    }

    /// Takes a source that was [marked lost](Self::mark_lost) for one that stopped, where it was
    /// last heard.
    ///
    /// Returns [`Event::StoppedUnheard`] if it was playing and lost, and `None` otherwise. A
    /// Start that waits for its clock still does, and starts at beat 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::system::{Message, RealTime};
    /// use tutti_midi1::transport::{Event, Follower};
    ///
    /// let mut follower = Follower::new();
    /// follower.receive(Message::RealTime(RealTime::Start));
    /// follower.receive(Message::RealTime(RealTime::TimingClock));
    /// assert_eq!(follower.mark_stopped(), None); // not lost
    ///
    /// follower.mark_lost();
    /// assert_eq!(follower.mark_stopped(), Some(Event::StoppedUnheard));
    /// assert!(!follower.is_playing());
    /// ```
    pub fn mark_stopped(&mut self) -> Option<Event> {
        self.report_unheard_stop()
    }

    /// Returns whether a source that plays was [marked lost](Self::mark_lost), and has not
    /// since started or stopped.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::system::{Message, RealTime};
    /// use tutti_midi1::transport::Follower;
    ///
    /// let mut follower = Follower::new();
    /// follower.receive(Message::RealTime(RealTime::Start));
    /// follower.receive(Message::RealTime(RealTime::TimingClock));
    /// follower.mark_lost();
    /// assert!(follower.is_lost());
    ///
    /// follower.receive(Message::RealTime(RealTime::Stop));
    /// assert!(!follower.is_lost());
    /// ```
    #[must_use]
    pub const fn is_lost(&self) -> bool {
        self.lost.is_some()
    }

    /// Counts clocks that passed while the source was silent, at the period you measured.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::system::{Message, RealTime};
    /// use tutti_midi1::transport::Follower;
    /// use tutti_units::Beat;
    ///
    /// let mut follower = Follower::new();
    /// follower.receive(Message::RealTime(RealTime::Start));
    /// follower.receive(Message::RealTime(RealTime::TimingClock));
    /// follower.mark_missed(23);
    /// assert_eq!(follower.position(), Beat::new(1.0));
    /// ```
    pub fn mark_missed(&mut self, clocks: u64) {
        if self.playing {
            self.next = self.next.saturating_add(clocks);
        }
    }

    /// Returns whether [`receive`](Self::receive) reads `message`: a Song Position Pointer, a
    /// Song Select, or a Start, Continue, Stop, Timing Clock or System Reset. Every other
    /// message says nothing to a follower, so one that passes messages on can leave it out.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::system::{Message, RealTime};
    /// use tutti_midi1::transport::Follower;
    ///
    /// assert!(Follower::takes(Message::RealTime(RealTime::TimingClock)));
    /// assert!(!Follower::takes(Message::RealTime(RealTime::ActiveSensing)));
    /// ```
    #[must_use]
    pub const fn takes(message: Message) -> bool {
        matches!(
            message,
            Message::Common(Common::SongPositionPointer(_) | Common::SongSelect(_))
                | Message::RealTime(
                    RealTime::TimingClock
                        | RealTime::Start
                        | RealTime::Continue
                        | RealTime::Stop
                        | RealTime::Reset
                )
        )
    }

    /// Takes a System message and returns what it said. Messages of other kinds say nothing.
    ///
    /// # Examples
    ///
    /// See [the module](self#examples).
    pub fn receive(&mut self, message: Message) -> Events {
        if !self.follows {
            return Events::default();
        }
        match message {
            Message::Common(Common::SongPositionPointer(pointer)) => {
                let stopped = self.report_unheard_stop();
                if self.playing || self.starting == Some(Starting::Start) {
                    self.ignored = self.ignored.saturating_add(1);
                    return Events([stopped, None]);
                }
                self.next = u64::from(pointer.get()) * CLOCKS_PER_MIDI_BEAT;
                Events([stopped, Some(Event::Locate(self.position()))])
            }
            Message::Common(Common::SongSelect(song)) => {
                self.song = Some(song);
                Events::from_event(Event::Song(song))
            }
            Message::Common(_) => Events::default(),
            Message::RealTime(RealTime::Start) => {
                // Redundant while playing, unless it may have stopped unheard. The clock that
                // follows says it plays, so no stop is reported.
                if self.playing && self.lost.is_none() {
                    return Events::default();
                }
                self.next = 0;
                self.starting = Some(Starting::Start);
                Events::default()
            }
            Message::RealTime(RealTime::Continue) => {
                if self.playing && self.lost.is_none() {
                    return Events::default();
                }
                let stopped = self.report_unheard_stop();
                // A Start that waits for its clock stays one.
                self.starting = self.starting.or(Some(Starting::Continue));
                Events([stopped, None])
            }
            Message::RealTime(RealTime::Stop) => {
                self.starting = None;
                self.lost = None;
                if !core::mem::take(&mut self.playing) {
                    return Events::default();
                }
                Events::from_event(Event::Stop(self.position()))
            }
            Message::RealTime(RealTime::TimingClock) => {
                // A source sends clocks while stopped too, so one that returns after a silence
                // does not say it still plays.
                let at = self.position();
                if self.starting.take().is_some() {
                    self.lost = None;
                    self.playing = true;
                    self.next = self.next.saturating_add(1);
                    Events::from_event(Event::Play(at))
                } else if self.playing {
                    self.next = self.next.saturating_add(1);
                    Events::from_event(Event::Tick(at))
                } else {
                    Events::default()
                }
            }
            Message::RealTime(RealTime::Reset) => {
                let playing = core::mem::take(&mut self.playing);
                self.starting = None;
                self.lost = None;
                self.next = 0;
                Events::from_event(if playing {
                    Event::Stop(Beat::ZERO)
                } else {
                    Event::Locate(Beat::ZERO)
                })
            }
            Message::RealTime(RealTime::ActiveSensing) => Events::default(),
        }
    }

    /// For a message only a stopped source sends: one lost while playing did stop.
    fn report_unheard_stop(&mut self) -> Option<Event> {
        let silent_from = self.lost.take()?;
        if !core::mem::take(&mut self.playing) {
            return None;
        }
        // A Start that waits for its clock has returned to zero already.
        if self.starting != Some(Starting::Start) {
            self.next = silent_from;
        }
        Some(Event::StoppedUnheard)
    }
}

fn clock_beat(clock: u64) -> Beat {
    Beat::new(clock as f64 / CLOCKS_PER_QUARTER as f64)
}

#[cfg(test)]
mod tests;
