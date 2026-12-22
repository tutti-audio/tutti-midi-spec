//! Shared types of the assemblers, which join the packets of multi-packet messages
//! ([`sysex7::Assembler`](crate::sysex7::Assembler),
//! [`sysex8::Assembler`](crate::sysex8::Assembler),
//! [`TextAssembler`](crate::flex::TextAssembler) and
//! [`Assembler`](crate::mixed_data_set::Assembler)): [`Step`] is the result of each
//! `push`, and [`CapacityError`] is the error from creating one. [`message_len`] and
//! [`messages`] cut a batch of packets between messages without assembling them.

mod spans;

pub use spans::{message_len, messages};

use crate::{Group, Ump};
use tutti_units::Losses;

/// The result of giving one packet to an assembler.
///
/// M2-104 Table 9 (the Form field: Complete, Start, Continue, End) and Table 18 (System Exclusive).
///
/// `T` is what the assembler hands on when a message completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step<T> {
    /// The packet is not part of any message this assembler reads; handle it yourself.
    Ignored,
    /// The packet was consumed, but no message is complete yet: it is the start or middle
    /// of a message, part of one being discarded (and counted), or not a well-formed
    /// packet.
    Consumed,
    /// A message completed.
    Complete(T),
}

/// The error returned when an assembler cannot be created over the buffer and lane count it
/// was given.
///
/// M2-104 sections 7.8 and 7.9 (simultaneous System Exclusive 8 Stream IDs, simultaneous Mixed Data Set messages) and section 2.1.2 (16 Groups).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum CapacityError {
    /// More simultaneous messages were requested (`simultaneous`) than the `max` of 16 Groups of
    /// a UMP stream allow.
    #[error("{simultaneous} simultaneous asked for, and a stream has at most {max}")]
    TooMany {
        /// The lane count asked for.
        simultaneous: usize,
        /// The most lanes an assembler has.
        max: usize,
    },
    /// The buffer is shorter than the lanes need.
    #[error("the buffer holds {have} bytes and the simultaneous need {need}")]
    TooLittleRoom {
        /// The buffer's length.
        have: usize,
        /// The bytes the lanes need: the lane count times a lane's length.
        need: usize,
    },
}

/// What one run of an assembler is doing: collecting a message (`A`), or
/// skipping the rest of one already dropped and counted (`D`, what it needs to
/// know to find the message's end).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Slot<A, D = ()> {
    /// A message being collected.
    Assembling(A),
    /// A message dropped and counted: its remaining packets are skipped up to
    /// its `End`.
    Discarding(D),
}

impl<A, D> Slot<A, D> {
    /// The slot once its message is lost: skipping the rest of it (`rest` says
    /// how to find its end) if one was being collected, `None` if it was
    /// already being skipped.
    pub(crate) fn lost(&self, rest: fn(&A) -> D) -> Option<Self> {
        match self {
            Self::Assembling(a) => Some(Self::Discarding(rest(a))),
            Self::Discarding(_) => None,
        }
    }
}

/// The most Groups a UMP stream has (M2-104 section 2.1.2), so the most slots a pool
/// has and the most lanes it lends.
const MAX_LANES: usize = 16;

/// A run of the stream `key` (a SysEx8 Stream ID, an MDS id) of a Group: the slot of an assembler keyed by
/// stream.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry<K, Q> {
    pub(crate) group: Group,
    pub(crate) key: K,
    pub(crate) run: Q,
}

impl<K: Copy, A, D> Entry<K, Slot<A, D>> {
    /// The entry once its message is lost, as [`Slot::lost`].
    pub(crate) fn lost(&self, rest: fn(&A) -> D) -> Option<Self> {
        let run = self.run.lost(rest)?;
        Some(Self {
            group: self.group,
            key: self.key,
            run,
        })
    }
}

/// A caller's buffer cut into `simultaneous` slots of `lane_len` bytes at its end,
/// sixteen run slots, and the count of messages dropped whole.
///
/// A slot is a lane's entry for an assembler keyed by stream (the slot index
/// is the lane), or a Group's for one keyed by Group (the run names its lane).
/// The bytes before the lanes are the owner's.
#[derive(Debug)]
pub(crate) struct LanePool<B, R> {
    buf: B,
    base: usize,
    lane_len: usize,
    simultaneous: usize,
    slots: [Option<R>; MAX_LANES],
    /// A run once its message is lost, if it was collecting one: a run
    /// skipping a message already counted has none.
    lost: fn(&R) -> Option<R>,
    dropped: Losses,
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, R: Copy> LanePool<B, R> {
    /// A pool over `buf` of `simultaneous` lanes (at most sixteen) of `lane_len` bytes,
    /// at the end of `buf`.
    ///
    /// # Errors
    ///
    /// [`CapacityError`] when `simultaneous` is past sixteen or `buf` is shorter than
    /// `simultaneous * lane_len`: a pool never lends fewer lanes than it was asked for.
    pub(crate) fn new(
        buf: B,
        lane_len: usize,
        simultaneous: usize,
        lost: fn(&R) -> Option<R>,
    ) -> Result<Self, CapacityError> {
        if simultaneous > MAX_LANES {
            return Err(CapacityError::TooMany {
                simultaneous,
                max: MAX_LANES,
            });
        }
        let room = buf.as_ref().len();
        let need = lane_len.saturating_mul(simultaneous);
        if room < need {
            return Err(CapacityError::TooLittleRoom { have: room, need });
        }
        Ok(Self::over(buf, room - need, lane_len, simultaneous, lost))
    }

    /// A pool of one lane, all of `buf`.
    pub(crate) fn one_lane(buf: B, lost: fn(&R) -> Option<R>) -> Self {
        let room = buf.as_ref().len();
        Self::over(buf, 0, room, 1, lost)
    }

    fn over(
        buf: B,
        base: usize,
        lane_len: usize,
        simultaneous: usize,
        lost: fn(&R) -> Option<R>,
    ) -> Self {
        Self {
            buf,
            base,
            lane_len,
            simultaneous,
            slots: [None; MAX_LANES],
            lost,
            dropped: Losses::ZERO,
        }
    }

    /// Slot `i`'s run.
    pub(crate) const fn slot(&self, i: usize) -> Option<R> {
        self.slots[i]
    }

    /// Every run there is.
    pub(crate) fn runs(&self) -> impl Iterator<Item = &R> {
        self.slots.iter().flatten()
    }

    /// Slot `i` holds `run`.
    pub(crate) fn set(&mut self, i: usize, run: R) {
        self.slots[i] = Some(run);
    }

    /// Slot `i`'s run is over with its message handed on or skipped to its
    /// end: nothing is counted.
    pub(crate) fn clear(&mut self, i: usize) {
        self.slots[i] = None;
    }

    /// Slot `i`'s run, leaving the slot empty.
    pub(crate) fn take(&mut self, i: usize) -> Option<R> {
        self.slots[i].take()
    }

    /// A message was dropped whole.
    pub(crate) fn count_drop(&mut self) {
        self.dropped += Losses::lost(1);
    }

    /// Messages dropped whole.
    pub(crate) const fn dropped(&self) -> Losses {
        self.dropped
    }

    /// The length of a lane, which is the longest message the pool holds.
    pub(crate) const fn lane_len(&self) -> usize {
        self.lane_len
    }

    /// How many lanes the pool has.
    pub(crate) const fn simultaneous(&self) -> usize {
        self.simultaneous
    }

    /// The whole buffer.
    pub(crate) fn buf(&self) -> &[u8] {
        self.buf.as_ref()
    }

    /// The whole buffer, writable.
    pub(crate) fn buf_mut(&mut self) -> &mut [u8] {
        self.buf.as_mut()
    }

    /// Where lane `lane` starts in the buffer.
    pub(crate) const fn lane_start(&self, lane: usize) -> usize {
        self.base + lane * self.lane_len
    }

    /// Lane `lane`.
    pub(crate) fn lane(&self, lane: usize) -> &[u8] {
        &self.buf.as_ref()[self.lane_start(lane)..][..self.lane_len]
    }

    /// Lane `lane`, writable.
    pub(crate) fn lane_mut(&mut self, lane: usize) -> &mut [u8] {
        let start = self.lane_start(lane);
        &mut self.buf.as_mut()[start..][..self.lane_len]
    }

    /// The first slot below the lane count that holds a run `matches` accepts.
    pub(crate) fn find(&self, matches: impl Fn(&R) -> bool) -> Option<usize> {
        (0..self.simultaneous).find(|&i| self.slots[i].as_ref().is_some_and(&matches))
    }

    /// The first slot below the lane count that is empty, else the first one
    /// skipping a message already counted: a new message takes a lane before
    /// the memory of a lost one does.
    pub(crate) fn reclaimable(&self) -> Option<usize> {
        self.free().or_else(|| {
            (0..self.simultaneous).find(|&i| {
                self.slots[i]
                    .as_ref()
                    .is_some_and(|r| (self.lost)(r).is_none())
            })
        })
    }

    /// The first slot below the lane count that is empty.
    pub(crate) fn free(&self) -> Option<usize> {
        (0..self.simultaneous).find(|&i| self.slots[i].is_none())
    }

    /// The first lane no run holds, `kept` naming the lane a run holds if it
    /// holds one.
    pub(crate) fn free_lane(&self, kept: impl Fn(&R) -> Option<usize>) -> Option<usize> {
        (0..self.simultaneous).find(|&lane| {
            !self
                .slots
                .iter()
                .flatten()
                .any(|run| kept(run) == Some(lane))
        })
    }

    /// Slot `i`'s message ends without its `End` (another packet of its
    /// Group, or a gap upstream): counted if it was being collected, and
    /// its remaining packets are skipped silently up to its `End` or the next
    /// message's `Start` (a `Complete` ends nothing). A run already skipping, or no run, changes nothing.
    pub(crate) fn lose(&mut self, i: usize) {
        if let Some(run) = self.slots[i].as_ref().and_then(self.lost) {
            self.slots[i] = Some(run);
            self.dropped += Losses::lost(1);
        }
    }

    /// A `Start` begins a message in slot `i`, or an abort `End` ends one: the
    /// run it finds there is over, counted if it was collecting a message, and
    /// the slot is free. A `Complete` is no run: it only `lose`s an open
    /// message, and the skipping of a lost one goes on to its `End`.
    pub(crate) fn supersede(&mut self, i: usize) {
        self.lose(i);
        self.slots[i] = None;
    }

    /// `ump` is not a packet of the stream: it loses its Group's message, unless it
    /// is a System Real Time message, which may sit inside a message (M2-104
    /// section 7.7.1; a Flex text message takes a JR Clock message too, section 7.5.2, which
    /// has no Group and loses nothing here).
    pub(crate) fn interrupt(&mut self, ump: Ump) {
        if let Some(group) = ump.group()
            && !ump.is_system_real_time()
        {
            self.lose(group.index());
        }
    }

    /// Every message being collected is lost: an upstream queue dropped what
    /// followed the packets just pushed, or the consumer was reset.
    pub(crate) fn reset(&mut self) {
        for i in 0..MAX_LANES {
            self.lose(i);
        }
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, A: Copy, D: Copy> LanePool<B, Slot<A, D>> {
    /// The message of slot `i` is dropped whole: counted once, here, and the
    /// rest of it skipped (`rest` says how to find its end).
    pub(crate) fn drop_whole(&mut self, i: usize, rest: D) {
        self.set(i, Slot::Discarding(rest));
        self.count_drop();
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, K: Copy + PartialEq, A: Copy, D: Copy>
    LanePool<B, Entry<K, Slot<A, D>>>
{
    /// The message of the stream `key` of `group` in slot `i` is dropped whole:
    /// counted, and the rest of it skipped (`rest` says how to find its end).
    pub(crate) fn drop_whole_key(&mut self, i: usize, group: Group, key: K, rest: D) {
        self.set_key(i, group, key, Slot::Discarding(rest));
        self.count_drop();
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, K: Copy + PartialEq, Q: Copy> LanePool<B, Entry<K, Q>> {
    /// The lane of the stream `key` of `group`.
    pub(crate) fn find_key(&self, group: Group, key: K) -> Option<usize> {
        self.find(|e| e.group == group && e.key == key)
    }

    /// Lane `i` holds `run` of the stream `key` of `group`.
    pub(crate) fn set_key(&mut self, i: usize, group: Group, key: K, run: Q) {
        self.slots[i] = Some(Entry { group, key, run });
    }
}
