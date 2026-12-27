//! Following MIDI Time Code: [`Follower`].

use core::time::Duration;

use tutti_midi1::system::QuarterFrame;
use tutti_music::SmpteFrameRate;
use tutti_ump::Instant;
use tutti_units::{Losses, Seconds};

use super::{Labels, QuarterFrameCycle, Rate, TimeCode};
use crate::machine_control::{Position, Subframes, TimeLabel};
use crate::sample_dump::{Handshake, HandshakeFlag};

/// The Quarter Frames of a set.
const PIECES: u8 = 8;
/// The most frames a set's time is past the set before it: two, or less where a video source
/// repeats a frame.
const MAX_SET_ADVANCE: i64 = 2;
/// The frames two times may differ by and still agree.
const AGREEMENT_FRAMES: f64 = 2.0;
/// The sets that do not advance after which the source is standing.
const SETS_TO_STAND: u8 = 2;
/// The Quarter Frames, and the sets, the fit looks back on.
const OFFSET_WINDOW: usize = 32;
const ARRIVALS: usize = 64;
/// The arrivals in a row, all off the same way by more than half a period, that say the pieces
/// have moved: the input stalled, or the source did.
const LATE_PIECES_TO_MOVE: u8 = 3;
/// The points from which a slope is fitted and not taken as nothing.
const MIN_POINTS_FOR_SLOPE: usize = 8;
/// The Quarter Frames since the last start after which the figures are steady.
const PIECES_TO_LOCK: u64 = 16;
/// The periods of silence after which the source is lost.
const SILENT_PERIODS: f64 = 4.0;
/// The silence that is never taken for a loss, in seconds.
const MIN_SILENCE: f64 = 0.05;
/// The fastest and slowest speed followed, as a factor of the rate's own.
const SPEED_LIMITS: (f64, f64) = (0.5, 2.0);

/// A place in time code, to a fraction of a frame.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::mtc::{Labels, Moment, Rate};
///
/// let origin = Labels { hours: 0, minutes: 0, seconds: 1, frames: 0 };
/// let moment = Moment { rate: Rate::Fps25, frames: 37.5 };
/// assert_eq!(moment.seconds_since(origin).get(), 0.5);
/// assert_eq!(moment.time_code().labels().frames, 12);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    /// The frame rate of the time code.
    pub rate: Rate,
    /// The frames that pass from `00:00:00:00` to here, `0` up to a day of them.
    pub frames: f64,
}

impl Moment {
    /// Creates the place `frames` after `00:00:00:00`, wrapped into one day.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Moment, Rate};
    ///
    /// let day = 25.0 * 86_400.0;
    /// assert_eq!(Moment::wrapping(Rate::Fps25, -1.0).frames, day - 1.0);
    /// ```
    #[must_use]
    pub fn wrapping(rate: Rate, frames: f64) -> Self {
        let day = day(rate);
        let turned = frames % day;
        Self {
            rate,
            frames: if turned < 0.0 { turned + day } else { turned },
        }
    }

    /// Creates the place `seconds` after `origin`, wrapped into one day.
    ///
    /// The origin is read at `rate`, as [`TimeCode::clamped`] reads it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Labels, Moment, Rate};
    /// use tutti_units::Seconds;
    ///
    /// let origin = Labels { hours: 1, minutes: 0, seconds: 0, frames: 0 };
    /// let moment = Moment::from_seconds(Seconds::new(2.0), origin, Rate::Fps25);
    /// assert_eq!(moment.seconds_since(origin).get(), 2.0);
    /// ```
    #[must_use]
    pub fn from_seconds(seconds: Seconds, origin: Labels, rate: Rate) -> Self {
        let origin = TimeCode::clamped(rate, origin).frame_count() as f64;
        Self::wrapping(rate, origin + seconds.get() * frames_per_second(rate))
    }

    /// Returns this place as a Machine Control [`Position`], to the nearest hundredth of a frame.
    ///
    /// # Panics
    ///
    /// Never: a remainder of 100 is a subframe count.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Moment, Rate};
    ///
    /// // A thousandth of a frame before midnight rounds to midnight.
    /// let position = Moment::wrapping(Rate::Fps25, -0.001).position();
    /// assert_eq!(position.label.time_code().labels().hours, 0);
    /// ```
    #[must_use]
    pub fn position(self) -> Position {
        let day = day(self.rate) * 100.0;
        // At most a day of hundredths, so the casts are of whole numbers in range.
        let hundredths = (self.frames * 100.0 + 0.5) as u64 % day as u64;
        let time = TimeCode::from_frame_count(hundredths / 100, self.rate);
        Position {
            label: TimeLabel::new(time),
            subframes: u8::try_from(hundredths % 100)
                .ok()
                .and_then(Subframes::new)
                .expect("a remainder of 100"),
        }
    }

    /// Returns the seconds from `origin` to here, going the nearer way round midnight.
    ///
    /// The origin is read at this moment's rate, as [`TimeCode::clamped`] reads it.
    ///
    /// See [`Moment`] for an example.
    #[must_use]
    pub fn seconds_since(self, origin: Labels) -> Seconds {
        let origin = TimeCode::clamped(self.rate, origin).frame_count() as f64;
        let ahead = shortest_offset(self.frames - origin, day(self.rate));
        Seconds::new(ahead / frames_per_second(self.rate))
    }

    /// Returns the frames of this rate from `earlier` to here, the shortest way round the day:
    /// negative when `earlier` is ahead. An `earlier` of another rate is taken as the same time
    /// of day.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Moment, Rate};
    ///
    /// let before_midnight = Moment::wrapping(Rate::Fps25, -1.0);
    /// let after = Moment::wrapping(Rate::Fps25, 1.0);
    /// assert_eq!(after.frames_since(before_midnight), 2.0);
    /// ```
    #[must_use]
    pub fn frames_since(self, earlier: Self) -> f64 {
        let there = earlier.frames * frames_per_second(self.rate) / frames_per_second(earlier.rate);
        shortest_offset(self.frames - there, day(self.rate))
    }

    /// Returns how long `00:00:00:00` to here takes, to the nearest hundredth of a frame: the
    /// frames at the rate, drop-frame labels counted.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::time::Duration;
    /// use tutti_universal_sysex::mtc::{Moment, Rate};
    ///
    /// let moment = Moment::wrapping(Rate::Fps25, 37.5);
    /// assert_eq!(moment.to_duration(), Duration::from_millis(1500));
    /// ```
    #[must_use]
    pub fn to_duration(self) -> Duration {
        let (frames, seconds) = SmpteFrameRate::from(self.rate).ratio();
        // At most a day of hundredths, so the cast is of a whole number in range.
        let hundredths = (self.frames * 100.0 + 0.5) as u64;
        Duration::from_nanos(hundredths * seconds * 10_000_000 / frames)
    }

    /// Returns the time code of the frame this is in.
    ///
    /// See [`Moment`] for an example.
    #[must_use]
    pub fn time_code(self) -> TimeCode {
        // A millionth of a frame short of a boundary is on it; the cast truncates.
        let frame = Self::wrapping(self.rate, self.frames + 1e-6).frames;
        TimeCode::from_frame_count(frame as u64, self.rate)
    }

    fn from_time_code(time: TimeCode) -> Self {
        Self {
            rate: time.rate(),
            frames: time.frame_count() as f64,
        }
    }
}

impl From<Position> for Moment {
    /// The place a Machine Control position names. Its colour, blank and sign flags are not read.
    fn from(position: Position) -> Self {
        let time = position.label.time_code();
        Self::wrapping(
            time.rate(),
            time.frame_count() as f64 + f64::from(position.subframes.get()) / 100.0,
        )
    }
}

/// Which way a source runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Time counts up.
    #[default]
    Forward,
    /// Time counts down.
    Reverse,
}

/// What a [`Follower`] tells of its source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// A Full Message named a position: go there. Time is not running until
    /// [`Started`](Self::Started).
    Cued {
        /// The position.
        time: Moment,
    },
    /// Time runs, and was at `time` at `at`.
    Started {
        /// The instant.
        at: Instant,
        /// The position then.
        time: Moment,
    },
    /// Where the running source is.
    Reading {
        /// The instant.
        at: Instant,
        /// The position then.
        time: Moment,
        /// The speed, as a factor of the frame rate.
        speed: f64,
        /// Whether enough has been heard for the figures to be steady.
        locked: bool,
    },
    /// The source stopped.
    Stopped {
        /// The instant.
        at: Instant,
        /// Where it stopped, when known.
        time: Option<Moment>,
    },
    /// A source that is not running is at a new position.
    Located {
        /// The position.
        time: Moment,
    },
    /// Nothing has come from a running source for too long.
    Lost {
        /// The instant it was given up.
        at: Instant,
    },
}

/// What a [`Follower`] has lost or passed over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FollowerCounts {
    /// Quarter Frames that never arrived, as the order of those that did shows.
    pub missed_pieces: Losses,
    /// Sets of Quarter Frames that could not be used: a piece missing, no time code, or a time
    /// that no second set confirmed.
    pub discarded_sets: Losses,
    /// Quarter Frames that arrived more than half a period off their place. The count saturates.
    pub late_pieces: u64,
    /// Full Messages that said what a running source already had. The count saturates.
    pub ignored_full_messages: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Stopped,
    /// A Full Message named where time will run from.
    Cued(TimeCode),
    Running,
    Standing,
    Lost,
}

/// A whole set of Quarter Frames.
#[derive(Clone, Copy, Debug)]
struct Set {
    time: TimeCode,
    /// The count of pieces at its first one.
    first: i64,
    /// The Quarter Frames from `00:00:00:00` to its time, not wrapped at midnight.
    quarters: i64,
    at: Instant,
}

impl Set {
    fn advance(&self, time: TimeCode) -> Option<i64> {
        time.frames_since(self.time)
    }

    /// The frames `time`, of a set that began at `first`, is past this one, if it can follow it.
    fn follows(&self, time: TimeCode, first: i64) -> Option<i64> {
        let sets = ((first - self.first) / i64::from(PIECES)).max(1);
        self.advance(time)
            .filter(|frames| (0..=MAX_SET_ADVANCE * sets).contains(frames))
    }
}

/// The last points of a line, for a fit that weighs its middle most.
#[derive(Clone, Copy, Debug)]
struct RecentPoints<const N: usize> {
    points: [(f64, f64); N],
    len: usize,
    next: usize,
}

impl<const N: usize> RecentPoints<N> {
    const EMPTY: Self = Self {
        points: [(0.0, 0.0); N],
        len: 0,
        next: 0,
    };

    fn push(&mut self, x: f64, y: f64) {
        self.points[self.next] = (x, y);
        self.next = (self.next + 1) % N;
        self.len = (self.len + 1).min(N);
    }

    /// Moves every point but the newest `newest` by `by` along `y`.
    fn shift_older(&mut self, newest: usize, by: f64) {
        for i in newest..self.len {
            self.points[(self.next + N - 1 - i) % N].1 += by;
        }
    }

    fn oldest_first(&self) -> impl Iterator<Item = (f64, f64)> + Clone + '_ {
        let oldest = (self.next + N - self.len) % N;
        (0..self.len).map(move |i| self.points[(oldest + i) % N])
    }

    /// The line `(slope, x0, y0)` through the points `keep` takes, or `None` for no points. With
    /// fewer than `from` points, or no spread, the slope is `flat`.
    fn fit_line(
        &self,
        default_slope: f64,
        min_points: usize,
        taper: bool,
        includes: impl Fn(f64, f64) -> bool + Copy,
    ) -> Option<(f64, f64, f64)> {
        let len = self.len;
        // One pass, about the oldest point, so that large counts lose no precision.
        let (first_x, first_y) = self.oldest_first().next()?;
        let mut sums = [0.0_f64; 5];
        let mut included = 0;
        for (i, (x, y)) in self.oldest_first().enumerate() {
            if !includes(x, y) {
                continue;
            }
            let end_weight = if taper {
                ((i + 1) * (len - i)) as f64
            } else {
                1.0
            };
            let (weight, x, y) = (end_weight * end_weight, x - first_x, y - first_y);
            let terms = [
                weight,
                weight * x,
                weight * y,
                weight * x * x,
                weight * x * y,
            ];
            for (sum, term) in sums.iter_mut().zip(terms) {
                *sum += term;
            }
            included += 1;
        }
        let [total, sum_x, sum_y, sum_xx, sum_xy] = sums;
        if total <= 0.0 {
            return None;
        }
        let (x0, y0) = (sum_x / total, sum_y / total);
        let (cross, square) = (sum_xy - sum_x * y0, sum_xx - sum_x * x0);
        let slope = if included >= min_points && square > 0.0 {
            cross / square
        } else {
            default_slope
        };
        let (x0, y0) = (x0 + first_x, y0 + first_y);
        Some((slope, x0, y0))
    }
}

/// The pieces of the set under way.
#[derive(Clone, Copy, Debug)]
struct Pieces {
    latest_number: Option<u8>,
    /// Counts every piece that passed, the missed ones too.
    piece_count: i64,
    cycle: QuarterFrameCycle,
    collected: u8,
    /// A piece that went the other way, waiting for a second.
    turn_candidate: Option<u8>,
}

impl Pieces {
    const EMPTY: Self = Self {
        latest_number: None,
        piece_count: 0,
        cycle: QuarterFrameCycle::ZERO,
        collected: 0,
        turn_candidate: None,
    };
}

/// Where the source was last placed.
#[derive(Clone, Copy, Debug)]
struct LastReading {
    time: Moment,
    at: Instant,
}

/// Follows a source of MIDI Time Code from its Quarter Frames, Full Messages and NAK.
///
/// Give it each message with the instant it arrived, and act on the [`Event`]s it adds to `out`,
/// at most three a call. Call [`on_timeout`](Self::on_timeout) when
/// [`deadline`](Self::deadline) passes. It reads no clock, and nothing it does allocates.
///
/// # Rules
///
/// - **Start.** RP-004 asks a reader for one whole set of eight pieces, first to last, before it
///   has a time, and for every later set to be checked. Without a Full Message before it, this
///   follower takes two sets that agree, so that one corrupted set moves nothing.
/// - **Full Message.** The source is there at once, [`Cued`](Event::Cued). Time runs from the first
///   Quarter Frame after it, and not before. That Quarter Frame's set may begin up to two frames
///   past the time cued, and piece 0 states which.
/// - **Where it is.** A set states the time of its first piece and is whole seven quarter frames
///   later, so the position read then is two frames on from the set's time, to a quarter frame.
/// - **Direction** follows the order of the pieces, turned by two steps back in a row. In reverse
///   each set gives [`Located`](Event::Located).
/// - **Standing.** Two sets with no advance stop it. A jump is taken from two sets that agree.
/// - **Silence** of four periods, 50 ms at least, loses a running source.
/// - **Speed**, from half to twice, is fitted over the last 64 pieces, late arrivals left out.
///   Three in a row late or early alike say the input stalled, and the fit moves to them.
///
/// Specification: RP-004, sections "Quarter Frame Messages" and "Full Message".
///
/// # Examples
///
/// ```
/// use tutti_ump::Instant;
/// use tutti_universal_sysex::mtc::{Event, Follower, Rate, TimeCode};
///
/// let mut follower = Follower::new();
/// let mut events = Vec::new();
/// for piece in 0..16u64 {
///     // Two sets at 25 frames a second, a piece each 10 ms.
///     let set = TimeCode::from_frame_count(100 + 2 * (piece / 8), Rate::Fps25);
///     let frame = set.quarter_frames().frames()[piece as usize % 8];
///     let at = Instant::from_micros(piece * 10_000);
///     follower.receive_quarter_frame(frame, at, &mut events);
/// }
/// assert!(matches!(events[0], Event::Started { .. }));
/// ```
#[derive(Clone, Debug)]
pub struct Follower {
    mode: Mode,
    direction: Direction,
    pieces: Pieces,
    /// Arrival seconds since `epoch`, against the piece count.
    arrivals: RecentPoints<ARRIVALS>,
    /// What the sets state in Quarter Frames, less the piece count, against the count.
    offsets: RecentPoints<OFFSET_WINDOW>,
    epoch: Option<Instant>,
    /// The last piece, and the period the pieces had then.
    last_piece: Option<(Instant, f64)>,
    /// A count and the arrival the last fit gave it.
    arrival_fit: Option<(f64, f64)>,
    /// The arrivals in a row that are off the fit the same way, and how far the first of them
    /// was, in seconds.
    late_run: (u8, f64),
    pieces_since_start: u64,
    last_set: Option<Set>,
    jump_set: Option<Set>,
    /// The set `last` came from a Full Message: the first whole set may state its time again.
    cued: bool,
    unmoved_sets: u8,
    last_reading: Option<LastReading>,
    speed: f64,
    counts: FollowerCounts,
}

impl Default for Follower {
    fn default() -> Self {
        Self::new()
    }
}

impl Follower {
    /// Creates a follower that has heard nothing.
    ///
    /// See [`Follower`] for an example.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mode: Mode::Stopped,
            direction: Direction::Forward,
            pieces: Pieces::EMPTY,
            arrivals: RecentPoints::EMPTY,
            offsets: RecentPoints::EMPTY,
            epoch: None,
            last_piece: None,
            arrival_fit: None,
            late_run: (0, 0.0),
            pieces_since_start: 0,
            last_set: None,
            jump_set: None,
            cued: false,
            unmoved_sets: 0,
            last_reading: None,
            speed: 1.0,
            counts: FollowerCounts::default(),
        }
    }

    /// Takes a Quarter Frame that arrived at `at`.
    ///
    /// See [`Follower`] for an example.
    pub fn receive_quarter_frame(
        &mut self,
        frame: QuarterFrame,
        at: Instant,
        out: &mut impl Extend<Event>,
    ) {
        self.on_timeout(at, out);
        let number = frame.message_type().get();
        if self.pieces.latest_number == Some(number) {
            return;
        }
        let back = match self.direction {
            Direction::Forward => PIECES - 1,
            Direction::Reverse => 1,
        };
        let against = |from: u8| number == (from + back) % PIECES;
        if self.pieces.turn_candidate.take().is_some_and(against) {
            self.reverse_direction(at, out);
            self.pieces.latest_number = Some(number);
            self.pieces.piece_count = i64::from(number);
            return;
        }
        if self.pieces.latest_number.is_some_and(against) {
            self.pieces.turn_candidate = Some(number);
            return;
        }
        let step = self
            .pieces
            .latest_number
            .map(|latest| (number + PIECES - latest) % PIECES);
        self.pieces.latest_number = Some(number);
        match self.direction {
            Direction::Forward => self.receive_forward(frame, step, at, out),
            Direction::Reverse => self.receive_reverse(frame, at, out),
        }
    }

    /// Takes the time of a Full Message that arrived at `at`.
    ///
    /// A running source that already is within two frames of it is left as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::mtc::{Event, Follower, Rate, TimeCode};
    ///
    /// let mut follower = Follower::new();
    /// let mut events = Vec::new();
    /// let time = TimeCode::from_frame_count(250, Rate::Fps25);
    /// follower.receive_full_message(time, Instant::from_micros(0), &mut events);
    /// assert!(matches!(events[..], [Event::Cued { .. }]));
    /// assert_eq!(follower.time(), Some(time)); // there, and not yet running
    /// assert_eq!(follower.deadline(), None);
    /// ```
    pub fn receive_full_message(
        &mut self,
        time: TimeCode,
        at: Instant,
        out: &mut impl Extend<Event>,
    ) {
        self.on_timeout(at, out);
        match (self.mode, self.last_reading) {
            (Mode::Running, Some(reading)) => {
                let here = self.moment_at(reading, at);
                let off = shortest_offset(
                    Moment::from_time_code(time).frames - here.frames,
                    day(here.rate),
                );
                if here.rate == time.rate() && off.abs() <= AGREEMENT_FRAMES {
                    self.counts.ignored_full_messages =
                        self.counts.ignored_full_messages.saturating_add(1);
                    return;
                }
                out.extend([Event::Stopped {
                    at,
                    time: Some(here),
                }]);
            }
            (Mode::Lost, _) => out.extend([Event::Stopped { at, time: None }]),
            _ => {}
        }
        self.reset();
        self.direction = Direction::Forward;
        self.mode = Mode::Cued(time);
        let time = Moment::from_time_code(time);
        self.last_reading = Some(LastReading { time, at });
        out.extend([Event::Cued { time }]);
    }

    /// Takes a Universal handshake that arrived at `at`. A NAK says that time has stopped; the
    /// other handshakes say nothing of time code.
    ///
    /// Specification: RP-004, after "Quarter Frame Message Implementation".
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::mtc::Follower;
    /// use tutti_universal_sysex::sample_dump::{Handshake, HandshakeFlag};
    ///
    /// let nak = Handshake { flag: HandshakeFlag::Nak, packet: U7::MIN };
    /// let mut events = Vec::new();
    /// Follower::new().receive_handshake(nak, Instant::from_micros(0), &mut events);
    /// assert!(events.is_empty()); // nothing was running
    /// ```
    pub fn receive_handshake(
        &mut self,
        handshake: Handshake,
        at: Instant,
        out: &mut impl Extend<Event>,
    ) {
        self.on_timeout(at, out);
        if handshake.flag == HandshakeFlag::Nak && matches!(self.mode, Mode::Running | Mode::Lost) {
            let time = self.last_reading.map(|reading| reading.time);
            out.extend([Event::Stopped { at, time }]);
            self.reset();
        }
    }

    /// Gives up a source that has been silent until `now`.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::mtc::{Event, Follower, Rate, TimeCode};
    ///
    /// let mut follower = Follower::new();
    /// let mut events = Vec::new();
    /// for piece in 0..16u64 {
    ///     let set = TimeCode::from_frame_count(2 * (piece / 8), Rate::Fps25);
    ///     let frame = set.quarter_frames().frames()[piece as usize % 8];
    ///     follower.receive_quarter_frame(frame, Instant::from_micros(piece * 10_000), &mut events);
    /// }
    /// let deadline = follower.deadline().unwrap();
    /// events.clear();
    /// follower.on_timeout(deadline, &mut events);
    /// assert_eq!(events, [Event::Lost { at: deadline }]);
    /// ```
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Event>) {
        let Some(deadline) = self.silence_deadline() else {
            return;
        };
        if now < deadline {
            return;
        }
        self.give_up(deadline, out);
    }

    /// Gives up a source known at `at` to be gone, as when its input is closed, without waiting
    /// for its silence. What [`on_timeout`](Self::on_timeout) does at the
    /// [`deadline`](Self::deadline), now: a running source gives [`Event::Lost`], at the deadline
    /// if that had passed already.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::mtc::{Event, Follower, Rate, TimeCode};
    ///
    /// let mut follower = Follower::new();
    /// let mut events = Vec::new();
    /// for piece in 0..16u64 {
    ///     let set = TimeCode::from_frame_count(2 * (piece / 8), Rate::Fps25);
    ///     let frame = set.quarter_frames().frames()[piece as usize % 8];
    ///     follower.receive_quarter_frame(frame, Instant::from_micros(piece * 10_000), &mut events);
    /// }
    /// events.clear();
    /// let at = Instant::from_micros(160_000);
    /// follower.mark_lost(at, &mut events);
    /// assert_eq!(events, [Event::Lost { at }]);
    /// assert_eq!(follower.deadline(), None);
    /// ```
    pub fn mark_lost(&mut self, at: Instant, out: &mut impl Extend<Event>) {
        let at = self
            .silence_deadline()
            .map_or(at, |deadline| at.min(deadline));
        self.give_up(at, out);
    }

    fn give_up(&mut self, at: Instant, out: &mut impl Extend<Event>) {
        self.pieces = Pieces::EMPTY;
        self.arrivals = RecentPoints::EMPTY;
        self.last_piece = None;
        self.arrival_fit = None;
        self.late_run = (0, 0.0);
        match self.mode {
            Mode::Running => {
                self.mode = Mode::Lost;
                out.extend([Event::Lost { at }]);
            }
            Mode::Standing => {
                self.mode = Mode::Stopped;
                self.last_set = None;
            }
            Mode::Stopped | Mode::Cued(_) | Mode::Lost => {}
        }
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout), or `None` while no source runs.
    ///
    /// See [`on_timeout`](Self::on_timeout) for an example.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.silence_deadline()
            .filter(|_| matches!(self.mode, Mode::Running | Mode::Standing))
    }

    /// Returns whether time runs: from the piece that gives [`Event::Started`] until
    /// [`Event::Stopped`] or [`Event::Lost`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::mtc::{Follower, Rate, TimeCode};
    ///
    /// let mut follower = Follower::new();
    /// let mut events = Vec::new();
    /// for piece in 0..16u64 {
    ///     let set = TimeCode::from_frame_count(2 * (piece / 8), Rate::Fps25);
    ///     let frame = set.quarter_frames().frames()[piece as usize % 8];
    ///     follower.receive_quarter_frame(frame, Instant::from_micros(piece * 10_000), &mut events);
    /// }
    /// assert!(follower.is_running());
    ///
    /// follower.on_timeout(follower.deadline().unwrap(), &mut events);
    /// assert!(!follower.is_running());
    /// ```
    #[must_use]
    pub const fn is_running(&self) -> bool {
        matches!(self.mode, Mode::Running)
    }

    /// Returns the time code of where the source was last placed.
    ///
    /// See [`receive_full_message`](Self::receive_full_message) for an example.
    #[must_use]
    pub fn time(&self) -> Option<TimeCode> {
        self.last_reading.map(|reading| reading.time.time_code())
    }

    /// Returns which way the pieces run.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::{Direction, Follower};
    ///
    /// assert_eq!(Follower::new().direction(), Direction::Forward);
    /// ```
    #[must_use]
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// Returns what has been passed over.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::mtc::Follower;
    ///
    /// assert_eq!(Follower::new().counts().discarded_sets.total(), 0);
    /// ```
    #[must_use]
    pub fn counts(&self) -> FollowerCounts {
        self.counts
    }

    fn silence_deadline(&self) -> Option<Instant> {
        let (at, period) = self.last_piece?;
        let silence = (SILENT_PERIODS * period).max(MIN_SILENCE);
        at.checked_add(Duration::from_secs_f64(silence))
    }

    fn reset(&mut self) {
        self.mode = Mode::Stopped;
        self.pieces = Pieces::EMPTY;
        self.arrivals = RecentPoints::EMPTY;
        self.offsets = RecentPoints::EMPTY;
        self.last_piece = None;
        self.arrival_fit = None;
        self.late_run = (0, 0.0);
        self.pieces_since_start = 0;
        self.last_set = None;
        self.jump_set = None;
        self.cued = false;
        self.unmoved_sets = 0;
        self.last_reading = None;
    }

    fn reverse_direction(&mut self, at: Instant, out: &mut impl Extend<Event>) {
        if matches!(self.mode, Mode::Running | Mode::Lost) {
            let time = self.last_reading.map(|reading| reading.time);
            out.extend([Event::Stopped { at, time }]);
        }
        self.reset();
        self.direction = match self.direction {
            Direction::Forward => Direction::Reverse,
            Direction::Reverse => Direction::Forward,
        };
    }

    fn receive_reverse(&mut self, frame: QuarterFrame, at: Instant, out: &mut impl Extend<Event>) {
        let number = frame.message_type().get();
        if number == PIECES - 1 {
            self.pieces.cycle = QuarterFrameCycle::ZERO.with(frame);
            self.pieces.collected = 1;
        } else if self.pieces.collected > 0 && number == PIECES - 1 - self.pieces.collected {
            self.pieces.cycle = self.pieces.cycle.with(frame);
            self.pieces.collected += 1;
        } else {
            self.pieces.collected = 0;
        }
        if self.pieces.collected < PIECES {
            return;
        }
        self.pieces.collected = 0;
        let Some(time) = TimeCode::from_cycle(self.pieces.cycle) else {
            self.count_discarded_set();
            return;
        };
        let time = Moment::from_time_code(time);
        self.last_reading = Some(LastReading { time, at });
        out.extend([Event::Located { time }]);
    }

    fn count_discarded_set(&mut self) {
        self.counts.discarded_sets += Losses::lost(1);
    }

    /// The seconds from the first piece last_reading.
    fn seconds_since_epoch(&mut self, at: Instant) -> f64 {
        let epoch = *self.epoch.get_or_insert(at);
        at.duration_since(epoch).as_secs_f64()
    }

    /// The piece count and the arrival time the pieces fit, and their period, in seconds.
    fn fit_arrivals(&self, nominal: f64) -> Option<(f64, f64, f64)> {
        let limits = |period: f64| period.clamp(nominal / SPEED_LIMITS.1, nominal / SPEED_LIMITS.0);
        let (first, x0, t0) = self.arrivals.fit_line(nominal, 2, false, |_, _| true)?;
        let first = limits(first);
        // A second pass without the arrivals that are more than half a period off.
        let near = |x: f64, t: f64| (t - t0 - first * (x - x0)).abs() <= first / 2.0;
        if self.arrivals.oldest_first().all(|(x, t)| near(x, t)) {
            return Some((first, x0, t0));
        }
        match self.arrivals.fit_line(first, 2, false, near) {
            Some((period, x1, t1)) => Some((limits(period), x1, t1)),
            None => Some((first, x0, t0)),
        }
    }

    fn receive_forward(
        &mut self,
        frame: QuarterFrame,
        step: Option<u8>,
        at: Instant,
        out: &mut impl Extend<Event>,
    ) {
        let number = frame.message_type().get();
        match step {
            Some(step) => {
                self.pieces.piece_count += i64::from(step);
                let missed = u64::from(step).saturating_sub(1);
                self.counts.missed_pieces += Losses::lost(missed);
            }
            None => self.pieces.piece_count = i64::from(number),
        }
        let count = self.pieces.piece_count as f64;
        let seconds = self.seconds_since_epoch(at);
        // How far this arrival is from where the last fit puts it.
        let off = self
            .last_piece
            .zip(self.arrival_fit)
            .map(|((_, period), (x, t))| (seconds - t - period * (count - x), period))
            .filter(|&(off, period)| off.abs() > period / 2.0);
        self.arrivals.push(count, seconds);
        match off {
            Some((off, period)) => {
                self.counts.late_pieces = self.counts.late_pieces.saturating_add(1);
                let (run, first) = self.late_run;
                self.late_run = if run > 0 && (off - first).abs() < period / 4.0 {
                    (run + 1, first)
                } else {
                    (1, off)
                };
                if self.late_run.0 >= LATE_PIECES_TO_MOVE {
                    self.arrivals
                        .shift_older(usize::from(LATE_PIECES_TO_MOVE), self.late_run.1);
                    self.late_run = (0, 0.0);
                }
            }
            None => self.late_run = (0, 0.0),
        }
        self.pieces_since_start = self.pieces_since_start.saturating_add(1);

        let cue = match self.mode {
            Mode::Cued(cue) => Some(cue),
            _ => None,
        };
        if let Some(cue) = cue {
            // Time runs from this piece, and it is the cue's time that it is at.
            let (time, quarters) = first_time_after_cue(cue, frame);
            self.offsets
                .push(count, (quarters - self.pieces.piece_count) as f64);
            self.last_set = Some(Set {
                time,
                first: self.pieces.piece_count,
                quarters,
                at,
            });
            self.cued = true;
            self.mode = Mode::Running;
        }

        if number == self.pieces.collected || number == 0 {
            if number == 0 {
                if self.pieces.collected > 0 {
                    self.count_discarded_set();
                }
                self.pieces.cycle = QuarterFrameCycle::ZERO;
                self.pieces.collected = 0;
            }
            self.pieces.cycle = self.pieces.cycle.with(frame);
            self.pieces.collected += 1;
        } else if self.pieces.collected > 0 {
            self.count_discarded_set();
            self.pieces.collected = 0;
        }
        let mut started = cue.is_some();
        if self.pieces.collected == PIECES {
            self.pieces.collected = 0;
            match TimeCode::from_cycle(self.pieces.cycle) {
                Some(time) => started |= self.receive_set(time, at, out),
                None => self.count_discarded_set(),
            }
        }

        let Some(last) = self.last_set else {
            self.last_piece = Some((at, 0.0));
            return;
        };
        let rate = last.time.rate();
        let nominal = 1.0 / (4.0 * frames_per_second(rate));
        let Some((period, x0, t0)) = self.fit_arrivals(nominal) else {
            return;
        };
        self.last_piece = Some((at, period));
        self.arrival_fit = Some((x0, t0));
        if self.mode != Mode::Running {
            return;
        }
        // Where the fit puts this arrival, which may be late or early.
        let here = x0 + (seconds - t0) / period;
        let Some((slope, x1, y1)) =
            self.offsets
                .fit_line(0.0, MIN_POINTS_FOR_SLOPE, true, |_, _| true)
        else {
            return;
        };
        let time = Moment::wrapping(rate, (here + y1 + slope * (here - x1)) / 4.0);
        self.last_reading = Some(LastReading { time, at });
        self.speed = nominal / period * (1.0 + slope);
        if started {
            out.extend([Event::Started { at, time }]);
        }
        if cue.is_none() {
            out.extend([Event::Reading {
                at,
                time,
                speed: self.speed,
                locked: self.pieces_since_start >= PIECES_TO_LOCK,
            }]);
        }
    }

    /// Takes the time of a whole set, and returns whether time starts with it.
    fn receive_set(&mut self, time: TimeCode, at: Instant, out: &mut impl Extend<Event>) -> bool {
        let first = self.pieces.piece_count - i64::from(PIECES - 1);
        let set = Set {
            time,
            first,
            quarters: 4 * time.frame_count() as i64,
            at,
        };
        let cued = core::mem::take(&mut self.cued);
        let follows = self.last_set.and_then(|last| {
            let advance = last.follows(time, first)?;
            Some((last, advance))
        });
        match (self.mode, follows) {
            (Mode::Stopped, Some((_, 0))) => {
                self.mode = Mode::Standing;
                self.last_set = Some(set);
                out.extend([Event::Located {
                    time: Moment::from_time_code(time),
                }]);
                false
            }
            (Mode::Stopped, Some(_)) => self.start_from(set),
            (Mode::Stopped | Mode::Cued(_), _) => {
                self.last_set = Some(set);
                false
            }
            (Mode::Lost, _) => {
                let went_on = self.last_set.is_some_and(|last| {
                    let since = at.duration_since(last.at).as_secs_f64();
                    let expected = since * self.speed * frames_per_second(time.rate());
                    last.advance(time).is_some_and(|advance| {
                        (advance as f64 - expected).abs() <= AGREEMENT_FRAMES
                    })
                });
                self.start_from(set);
                !went_on
            }
            (Mode::Running, Some((last, advance))) => {
                self.extend_run(set, last, advance);
                // The set that confirms a cue may state the cue's own time.
                self.unmoved_sets = if advance == 0 && !cued {
                    self.unmoved_sets.saturating_add(1)
                } else {
                    0
                };
                if self.unmoved_sets >= SETS_TO_STAND {
                    self.mode = Mode::Standing;
                    let time = Moment::from_time_code(time);
                    self.last_reading = Some(LastReading { time, at });
                    out.extend([Event::Stopped {
                        at,
                        time: Some(time),
                    }]);
                }
                false
            }
            (Mode::Standing, Some((_, 0))) => {
                self.last_set = Some(set);
                self.jump_set = None;
                false
            }
            (Mode::Standing, Some(_)) => self.start_from(set),
            (Mode::Running | Mode::Standing, None) => {
                let confirmed = self.jump_set.and_then(|jump| jump.follows(time, first));
                match confirmed {
                    Some(advance) if self.mode == Mode::Running || advance > 0 => {
                        self.start_from(set)
                    }
                    Some(_) => {
                        self.last_set = Some(set);
                        self.jump_set = None;
                        out.extend([Event::Located {
                            time: Moment::from_time_code(time),
                        }]);
                        false
                    }
                    None => {
                        if self.jump_set.replace(set).is_some() {
                            self.count_discarded_set();
                        }
                        false
                    }
                }
            }
        }
    }

    fn start_from(&mut self, set: Set) -> bool {
        self.mode = Mode::Running;
        self.pieces_since_start = u64::from(PIECES);
        self.offsets = RecentPoints::EMPTY;
        self.offsets
            .push(set.first as f64, (set.quarters - set.first) as f64);
        self.last_set = Some(set);
        self.jump_set = None;
        self.unmoved_sets = 0;
        true
    }

    fn extend_run(&mut self, mut set: Set, last: Set, advance: i64) {
        set.quarters = last.quarters + 4 * advance;
        self.offsets
            .push(set.first as f64, (set.quarters - set.first) as f64);
        self.last_set = Some(set);
        if self.jump_set.take().is_some() {
            self.count_discarded_set();
        }
    }

    /// Where a source placed at `heard` is by `at`.
    fn moment_at(&self, reading: LastReading, at: Instant) -> Moment {
        let since = at.duration_since(reading.at).as_secs_f64();
        let frames = since * self.speed * frames_per_second(reading.time.rate);
        Moment::wrapping(reading.time.rate, reading.time.frames + frames)
    }
}

/// The time code frames of a second.
/// Where time begins at `piece`, the first Quarter Frame after a Full Message that said `cue`:
/// the time code of its set, and the piece's place in quarter frames.
///
/// A source may begin its sets on a later frame than the one it cued, up to the two a set spans,
/// and piece 0 states the low four bits of the frame number of its own.
fn first_time_after_cue(cue: TimeCode, piece: QuarterFrame) -> (TimeCode, i64) {
    let number = piece.message_type().get();
    let at = cue.frame_count();
    let states = |time: &TimeCode| time.labels().frames % 16 == piece.nibble().get();
    let time = (0..=MAX_SET_ADVANCE.unsigned_abs())
        .map(|ahead| TimeCode::from_frame_count(at + ahead, cue.rate()))
        .find(|time| number == 0 && states(time))
        .unwrap_or(cue);
    (time, 4 * time.frame_count() as i64 + i64::from(number))
}

fn frames_per_second(rate: Rate) -> f64 {
    let (frames, seconds) = SmpteFrameRate::from(rate).ratio();
    frames as f64 / seconds as f64
}

/// The frames of a day.
fn day(rate: Rate) -> f64 {
    SmpteFrameRate::from(rate).frames_per_day() as f64
}

/// `frames`, less than a day either way, the nearer way round a day of `day` frames.
fn shortest_offset(frames: f64, day: f64) -> f64 {
    let turned = if frames < 0.0 { frames + day } else { frames };
    if turned > day / 2.0 {
        turned - day
    } else {
        turned
    }
}
