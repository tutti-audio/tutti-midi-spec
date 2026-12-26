//! Following another device's MIDI Clock: where it is in the song and whether it plays.
//!
//! [`Follower`] reads the System messages of an input. It keeps the song position and says
//! when playback starts, stops and moves. It measures no tempo and reads no clock: how long
//! a tick takes, and when a source has gone silent, are yours, and you tell it with
//! [`lose`](Follower::lose).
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
    fn one(event: Event) -> Self {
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
    /// A Start or Continue waits for its first clock.
    starting: bool,
    /// The number of the next clock, from the start of the song.
    next: u64,
    song: Option<U7>,
    /// Silent while playing: it may have stopped unheard.
    lost: bool,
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
            starting: false,
            next: 0,
            song: None,
            lost: false,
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
            self.starting = false;
            self.lost = false;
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
        beat_of(self.next)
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

    /// Says that the source has gone silent for longer than its clocks can explain.
    ///
    /// It still counts as playing. If it then sends a Start, it is taken; a Continue or Song
    /// Position Pointer shows that it stopped in the silence, and gives [`Event::Stop`] first.
    /// Returns whether it was playing.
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
    /// assert!(follower.lose());
    /// ```
    pub fn lose(&mut self) -> bool {
        self.lost = self.playing;
        self.playing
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
    /// follower.missed(23);
    /// assert_eq!(follower.position(), Beat::new(1.0));
    /// ```
    pub fn missed(&mut self, clocks: u64) {
        if self.playing {
            self.next = self.next.saturating_add(clocks);
        }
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
                let stopped = self.heard_unheard_stop();
                self.next = u64::from(pointer.get()) * CLOCKS_PER_MIDI_BEAT;
                Events([stopped, Some(Event::Locate(self.position()))])
            }
            Message::Common(Common::SongSelect(song)) => {
                self.song = Some(song);
                Events::one(Event::Song(song))
            }
            Message::Common(_) => Events::default(),
            Message::RealTime(RealTime::Start) => {
                if self.playing && !self.lost {
                    return Events::default();
                }
                let stopped = self.heard_unheard_stop();
                self.next = 0;
                self.starting = true;
                Events([stopped, None])
            }
            Message::RealTime(RealTime::Continue) => {
                if self.playing && !self.lost {
                    return Events::default();
                }
                let stopped = self.heard_unheard_stop();
                self.starting = true;
                Events([stopped, None])
            }
            Message::RealTime(RealTime::Stop) => {
                self.starting = false;
                self.lost = false;
                if !core::mem::take(&mut self.playing) {
                    return Events::default();
                }
                Events::one(Event::Stop(self.position()))
            }
            Message::RealTime(RealTime::TimingClock) => {
                self.lost = false;
                let at = self.position();
                if core::mem::take(&mut self.starting) {
                    self.playing = true;
                    self.next = self.next.saturating_add(1);
                    Events::one(Event::Play(at))
                } else if self.playing {
                    self.next = self.next.saturating_add(1);
                    Events::one(Event::Tick(at))
                } else {
                    Events::default()
                }
            }
            Message::RealTime(RealTime::Reset) => {
                let stopped =
                    core::mem::take(&mut self.playing).then(|| Event::Stop(self.position()));
                self.starting = false;
                self.lost = false;
                self.next = 0;
                Events([stopped, Some(Event::Locate(self.position()))])
            }
            Message::RealTime(RealTime::ActiveSensing) => Events::default(),
        }
    }

    /// For a message only a stopped source sends: one lost while playing did stop.
    fn heard_unheard_stop(&mut self) -> Option<Event> {
        if core::mem::take(&mut self.lost) && core::mem::take(&mut self.playing) {
            return Some(Event::Stop(self.position()));
        }
        None
    }
}

fn beat_of(clock: u64) -> Beat {
    Beat::new(clock as f64 / CLOCKS_PER_QUARTER as f64)
}

#[cfg(test)]
mod tests;
