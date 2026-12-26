//! A unit's list of cues: [`CueList`].

use alloc::vec::Vec;

use tutti_midi1::U14;
use tutti_music::SmpteFrameRate;

use crate::device_id::{DeviceId, Recipient};
use crate::universal::{Addressed, NonRealTime, Read, RealTime, Universal};

use super::cueing::{self, Event as Cue, SetUp, SetUpTime, SetUpType, Special};
use super::{Event, Rate, TimeCode};

/// The cue list of one unit: the events it has been set up to carry out, and when.
///
/// Give it every message of an input ([`receive`](Self::receive)) and every event of the
/// [`Follower`](super::Follower) that reads the time code ([`follow`](Self::follow)). What it
/// returns is for the app to do.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U14;
/// use tutti_universal_sysex::DeviceId;
/// use tutti_universal_sysex::machine_control::Subframes;
/// use tutti_universal_sysex::mtc::cueing::{Event as Cue, SetUp, SetUpTime, SetUpType};
/// use tutti_universal_sysex::mtc::{CueList, Event, Labels, Moment, Rate, TimeCode};
/// use tutti_ump::Instant;
///
/// let mut list = CueList::new(DeviceId::new(5).unwrap(), 64);
/// let labels = Labels { hours: 0, minutes: 0, seconds: 1, frames: 0 };
/// let time_code = TimeCode::new(Rate::Fps25, labels).unwrap();
/// let time = SetUpTime { time_code, fractional_frames: Subframes::new(0).unwrap() };
/// let cue = Cue::CuePoint(U14::new(7).unwrap());
/// list.apply(&SetUp { time, action: SetUpType::Event(cue) })?;
///
/// let at = Instant::from_micros(0);
/// let started = Moment::wrapping(Rate::Fps25, 24.0);
/// assert_eq!(list.follow(&Event::Started { at, time: started }).count(), 0);
/// let reached = Moment::wrapping(Rate::Fps25, 25.25);
/// let reading = Event::Reading { at, time: reached, speed: 1.0, locked: false };
/// assert!(list.follow(&reading).eq([cue]));
/// # Ok::<(), tutti_universal_sysex::mtc::CueListFull>(())
/// ```
///
/// # Time
///
/// An event is carried out when the time code reaches its time plus the unit's offset (the
/// Special `00 00`, none at first), each to a hundredth of a frame and round midnight. Events
/// are carried out only as time runs forward: what a jump passes over, what is passed while the
/// source is silent and what a source running backwards meets are not. Events at one time are
/// carried out, and listed, in the order they were added; one that replaces another keeps its
/// place.
///
/// # What RP-004 leaves open
///
/// The offset is added to an event's time; a unit that runs behind the master writes it as a time
/// near 24 hours. A list starts enabled. An event of the type, number and time of one in the list
/// replaces it.
///
/// Specification: RP-004, sections "MIDI Cueing Set-Up Messages" and "Real Time MIDI Cueing
/// Set-Up Messages"; RP-013 Appendix D (the list is of time code events only).
#[derive(Clone, Debug)]
pub struct CueList {
    id: DeviceId,
    /// Sorted by time at `rate`, and at one time by `order`. Never longer than `capacity`.
    entries: Vec<Entry>,
    capacity: usize,
    /// The number the next event added is given.
    added: u64,
    rate: Rate,
    offset: Option<SetUpTime>,
    enabled: bool,
    /// The first hundredth of a frame not yet passed.
    next: Option<u64>,
    /// The last event said a time without time running.
    cued: bool,
}

/// One event of the list.
#[derive(Clone, Copy, Debug)]
struct Entry {
    time: SetUpTime,
    cue: Cue,
    /// Which was added first.
    order: u64,
}

impl Entry {
    fn hundredths(&self, rate: Rate) -> u64 {
        hundredths(self.time, rate)
    }
}

/// A cue list has no room for another event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the cue list is full")]
pub struct CueListFull;

/// What a message asks of the app.
#[derive(Debug)]
pub enum Received<'a> {
    /// Nothing: the list took the message in, or it was not for this unit.
    Nothing,
    /// A Real Time cue, or System Stop: act at once.
    Now(cueing::Message),
    /// An Event List Request: send these messages.
    List(Listing<'a>),
}

impl CueList {
    /// Creates the empty, enabled list of the unit with the ID `id`, with room for `capacity`
    /// events.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::mtc::CueList;
    ///
    /// let list = CueList::new(DeviceId::new(1).unwrap(), 16);
    /// assert_eq!((list.len(), list.capacity(), list.is_enabled()), (0, 16, true));
    /// ```
    #[must_use]
    pub fn new(id: DeviceId, capacity: usize) -> Self {
        Self {
            id,
            entries: Vec::with_capacity(capacity),
            capacity,
            added: 0,
            rate: Rate::Fps30,
            offset: None,
            enabled: true,
            next: None,
            cued: false,
        }
    }

    /// Returns the number of events in the list.
    ///
    /// See [`new`](Self::new) for an example.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns whether the list has no events.
    ///
    /// See [`new`](Self::new) for an example.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns how many events the list has room for.
    ///
    /// See [`new`](Self::new) for an example.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns whether events are carried out.
    ///
    /// See [`new`](Self::new) for an example.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Takes a received message.
    ///
    /// A Set-Up message (`7E`) changes the list; a Real Time cue (`7F`) is handed back. Any other
    /// message, and one for another unit, is [`Received::Nothing`].
    ///
    /// # Errors
    ///
    /// [`CueListFull`] for an event the list has no room for.
    ///
    /// # Examples
    ///
    /// A Real Time cue point is to be carried out as it arrives:
    ///
    /// ```
    /// use tutti_ump::sysex7;
    /// use tutti_universal_sysex::{DeviceId, read};
    /// use tutti_universal_sysex::mtc::cueing::Message;
    /// use tutti_universal_sysex::mtc::{CueList, Received};
    ///
    /// let mut list = CueList::new(DeviceId::new(1).unwrap(), 4);
    /// let bytes = [0xF0, 0x7F, 0x01, 0x05, 0x0B, 0x07, 0x00, 0xF7];
    /// let message = read(sysex7::Message::try_from(&bytes[..]).unwrap());
    /// assert!(matches!(list.receive(&message)?, Received::Now(Message::Event(_))));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn receive(&mut self, message: &Read) -> Result<Received<'_>, CueListFull> {
        let Read::Universal(Addressed { device_id, message }) = message else {
            return Ok(Received::Nothing);
        };
        if !matches!(*device_id, Recipient::AllCall) && *device_id != Recipient::Device(self.id) {
            return Ok(Received::Nothing);
        }
        match message {
            Universal::NonRealTime(NonRealTime::MidiTimeCode(set_up)) => self.apply(set_up),
            Universal::RealTime(RealTime::MidiCueing(now)) => Ok(Received::Now(*now)),
            _ => Ok(Received::Nothing),
        }
    }

    /// Carries out a set-up: adds or deletes an event, sets the offset, enables, disables or
    /// clears the list, or asks for it.
    ///
    /// # Errors
    ///
    /// [`CueListFull`] for an event the list has no room for.
    ///
    /// See [`CueList`] for an example.
    pub fn apply(&mut self, set_up: &SetUp) -> Result<Received<'_>, CueListFull> {
        let time = set_up.time;
        match set_up.action {
            SetUpType::Event(event) => self.add(time, event)?,
            SetUpType::DeletePunchIn(number) => self.delete(time, (Kind::PunchIn, number)),
            SetUpType::DeletePunchOut(number) => self.delete(time, (Kind::PunchOut, number)),
            SetUpType::DeleteEventStart(number) => self.delete(time, (Kind::Start, number)),
            SetUpType::DeleteEventStop(number) => self.delete(time, (Kind::Stop, number)),
            SetUpType::DeleteCuePoint(number) => self.delete(time, (Kind::Point, number)),
            SetUpType::Special(Special::TimeCodeOffset) => self.offset = Some(time),
            SetUpType::Special(Special::EnableEventList) => self.enabled = true,
            SetUpType::Special(Special::DisableEventList) => self.enabled = false,
            SetUpType::Special(Special::ClearEventList) => self.entries.clear(),
            SetUpType::Special(Special::SystemStop) => {
                return Ok(Received::Now(cueing::Message::SystemStop));
            }
            SetUpType::Special(Special::EventListRequest) => {
                self.sort_at(time.time_code.rate());
                let rate = self.rate;
                let from = hundredths(time, rate);
                let first = self
                    .entries
                    .partition_point(|entry| entry.hundredths(rate) < from);
                return Ok(Received::List(Listing {
                    entries: self.entries.get(first..).unwrap_or_default().iter(),
                    id: self.id,
                }));
            }
        }
        Ok(Received::Nothing)
    }

    /// Takes an event of the follower that reads the time code, and returns the events of the
    /// list that time has reached, in the order of their times.
    ///
    /// The time is passed by this call whether or not what it returns is read.
    ///
    /// See [`CueList`] for an example.
    pub fn follow(&mut self, event: &Event) -> Fired<'_> {
        let cued = core::mem::replace(&mut self.cued, false);
        let (time, runs) = match *event {
            Event::Cued { time } => {
                self.cued = true;
                self.next = None;
                (time, false)
            }
            Event::Located { time } => {
                self.next = None;
                (time, false)
            }
            Event::Started { time, .. } => {
                // After a cue time runs on from the cue; otherwise it starts here.
                if !cued {
                    self.next = None;
                }
                (time, true)
            }
            Event::Reading { time, .. } => (time, true),
            Event::Stopped {
                time: Some(time), ..
            } => (time, true),
            Event::Stopped { time: None, .. } | Event::Lost { .. } => {
                self.next = None;
                return Fired::none(&self.entries);
            }
        };
        self.sort_at(time.rate);
        let rate = self.rate;
        let day = day(rate);
        // At most a day of hundredths: the cast is in range, and rounds to the nearest.
        let now = (time.frames * 100.0 + 0.5) as u64 % day;
        let next = *self.next.get_or_insert(now);
        if !runs {
            return Fired::none(&self.entries);
        }
        let span = (now + day - next) % day;
        if span >= day / 2 {
            // Time is a little behind what it was: the reading's jitter.
            return Fired::none(&self.entries);
        }
        self.next = Some((now + 1) % day);
        if !self.enabled {
            return Fired::none(&self.entries);
        }
        let offset = self
            .offset
            .map_or(0, |offset| hundredths(offset, rate) % day);
        let start = (next + day - offset) % day;
        let first = self
            .entries
            .partition_point(|entry| entry.hundredths(rate) % day < start);
        Fired {
            entries: &self.entries,
            index: first,
            left: self.entries.len(),
            start,
            span,
            rate,
        }
    }

    fn add(&mut self, time: SetUpTime, cue: Cue) -> Result<(), CueListFull> {
        let identity = identity(&cue);
        let same =
            |entry: &&mut Entry| entry.time == time && self::identity(&entry.cue) == identity;
        if let Some(entry) = self.entries.iter_mut().find(same) {
            entry.cue = cue;
            return Ok(());
        }
        if self.entries.len() >= self.capacity {
            return Err(CueListFull);
        }
        let rate = self.rate;
        let key = hundredths(time, rate);
        let after = self
            .entries
            .partition_point(|entry| entry.hundredths(rate) <= key);
        let order = self.added;
        self.added += 1;
        self.entries.insert(after, Entry { time, cue, order });
        Ok(())
    }

    fn delete(&mut self, time: SetUpTime, identity: (Kind, U14)) {
        self.entries
            .retain(|entry| entry.time != time || self::identity(&entry.cue) != identity);
    }

    /// Orders the list by the times its labels name at `rate`. It sorts in place, and the order
    /// of adding decides between events at one time.
    fn sort_at(&mut self, rate: Rate) {
        if self.rate != rate {
            self.rate = rate;
            self.entries
                .sort_unstable_by_key(|entry| (entry.hundredths(rate), entry.order));
        }
    }
}

/// What tells one point of the list from another at the same time: each type has its own event
/// numbers, and the additional information is no part of it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    PunchIn,
    PunchOut,
    Start,
    Stop,
    Point,
    Name,
}

fn identity(event: &Cue) -> (Kind, U14) {
    match *event {
        Cue::PunchIn(number) => (Kind::PunchIn, number),
        Cue::PunchOut(number) => (Kind::PunchOut, number),
        Cue::EventStart(number) | Cue::EventStartWithAdditionalInformation(number, _) => {
            (Kind::Start, number)
        }
        Cue::EventStop(number) | Cue::EventStopWithAdditionalInformation(number, _) => {
            (Kind::Stop, number)
        }
        Cue::CuePoint(number) | Cue::CuePointWithAdditionalInformation(number, _) => {
            (Kind::Point, number)
        }
        Cue::EventName(number, _) => (Kind::Name, number),
    }
}

/// The hundredths of a frame from midnight to the labels of `time`, read at `rate`.
fn hundredths(time: SetUpTime, rate: Rate) -> u64 {
    let frames = TimeCode::clamped(rate, time.time_code.labels()).frame_count();
    frames * 100 + u64::from(time.fractional_frames.get())
}

fn day(rate: Rate) -> u64 {
    SmpteFrameRate::from(rate).frames_per_day() * 100
}

/// The events time has reached, from [`CueList::follow`]. A name is not one of them.
///
/// See [`CueList`] for an example.
#[derive(Debug)]
pub struct Fired<'a> {
    entries: &'a [Entry],
    index: usize,
    left: usize,
    /// The hundredth of a frame the reached times begin at, and how many follow it.
    start: u64,
    span: u64,
    rate: Rate,
}

impl<'a> Fired<'a> {
    fn none(entries: &'a [Entry]) -> Self {
        Self {
            entries,
            index: 0,
            left: 0,
            start: 0,
            span: 0,
            rate: Rate::Fps30,
        }
    }
}

impl Iterator for Fired<'_> {
    type Item = Cue;

    fn next(&mut self) -> Option<Cue> {
        while self.left > 0 {
            if self.index >= self.entries.len() {
                self.index = 0;
            }
            let &Entry { time, cue, .. } = self.entries.get(self.index)?;
            let day = day(self.rate);
            let ahead = (hundredths(time, self.rate) % day + day - self.start) % day;
            if ahead > self.span {
                self.left = 0;
                return None;
            }
            self.index += 1;
            self.left -= 1;
            if !matches!(cue, Cue::EventName(..)) {
                return Some(cue);
            }
        }
        None
    }
}

/// The Set-Up messages that answer an Event List Request, from the time it asked for on.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::DeviceId;
/// use tutti_universal_sysex::machine_control::Subframes;
/// use tutti_universal_sysex::mtc::cueing::{SetUp, SetUpTime, SetUpType, Special};
/// use tutti_universal_sysex::mtc::{CueList, Rate, Received, TimeCode};
///
/// let mut list = CueList::new(DeviceId::new(1).unwrap(), 4);
/// let time = SetUpTime {
///     time_code: TimeCode::from_frame_count(0, Rate::Fps25),
///     fractional_frames: Subframes::new(0).unwrap(),
/// };
/// let request = SetUp { time, action: SetUpType::Special(Special::EventListRequest) };
/// let Received::List(messages) = list.apply(&request)? else {
///     panic!("a list");
/// };
/// assert_eq!(messages.count(), 0); // the list is empty
/// # Ok::<(), tutti_universal_sysex::mtc::CueListFull>(())
/// ```
#[derive(Debug)]
pub struct Listing<'a> {
    entries: core::slice::Iter<'a, Entry>,
    id: DeviceId,
}

impl Iterator for Listing<'_> {
    type Item = Addressed;

    fn next(&mut self) -> Option<Addressed> {
        let &Entry { time, cue, .. } = self.entries.next()?;
        Some(Addressed {
            device_id: Recipient::Device(self.id),
            message: Universal::NonRealTime(NonRealTime::MidiTimeCode(SetUp {
                time,
                action: SetUpType::Event(cue),
            })),
        })
    }
}
