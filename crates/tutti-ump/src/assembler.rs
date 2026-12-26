//! Putting a long message back together from its packets.
//!
//! Some messages do not fit in one packet: System Exclusive (a maker's own data), a Mixed Data
//! Set (a large file) or a line of lyrics. An *assembler* takes the packets one at a time and
//! hands you the whole message. There are five:
//! [`sysex7::Assembler`](crate::sysex7::Assembler),
//! [`sysex8::Assembler`](crate::sysex8::Assembler),
//! [`mixed_data_set::Assembler`](crate::mixed_data_set::Assembler),
//! [`flex::TextAssembler`](crate::flex::TextAssembler) and
//! [`stream::TextAssembler`](crate::stream::TextAssembler).
//!
//! You give an assembler a buffer, which it never grows. Feed it every packet with `push`, and
//! it answers with a [`Step`]:
//!
//! ```
//! use tutti_ump::assembler::Step;
//! use tutti_ump::sysex7::{Assembler, Packet};
//! use tutti_ump::{Form, Group, Message, Ump};
//!
//! let packet = |form, data: &[u8]| {
//!     Ump::from(Message::SysEx7(Group::MIN, Packet::new(form, data).unwrap()))
//! };
//! let mut assembler = Assembler::boxed(32, 1)?;
//!
//! // The first half: nothing to hand on yet.
//! assert!(matches!(assembler.push(packet(Form::Start, &[1, 2, 3])), Step::Consumed));
//! // The last half: the whole message.
//! let Step::Complete(message) = assembler.push(packet(Form::End, &[4])) else {
//!     panic!("the message is whole");
//! };
//! assert_eq!(message.bytes().len(), 4);
//! # Ok::<(), tutti_ump::assembler::CapacityError>(())
//! ```
//!
//! [`message_len`] and [`messages`] find where one message ends in a batch of packets, without
//! joining anything. [`prefix_len`] takes as many whole messages as a limit allows.
//!
//! # Room for open messages
//!
//! The buffer is cut into *regions*, one for each message that can be arriving at the same time.
//! Each region is as long as the longest message.
//!
//! A constructor never gives fewer regions than you ask for. It returns a [`CapacityError`] if
//! the buffer is too short, or for more than 16 regions (one for each Group).
//!
//! # Lost messages
//!
//! A message that cannot be completed is dropped whole, never cut, and counted once in
//! `losses()`. That happens when:
//!
//! - another packet of its Group interrupts it,
//! - it outgrows its region,
//! - there is no free region for it,
//! - `reset` ends it, or
//! - a `Continue` or `End` arrives with nothing open, because the `Start` was missed.
//!
//! The rest of a dropped message is skipped silently, up to its `End` or until the next `Start`.
//! A `Complete` packet is a whole message of its own: it is delivered, and a message it finds
//! open is lost.
//!
//! One packet counts at most two losses: the open message it ends and the new one it cannot
//! take. A message that no region can remember is counted again by each of its packets.
//!
//! # Differences between assemblers
//!
//! SysEx7 allows no other message between a `Start` and an `End` on the same Group (M2-104
//! section 7.7), so an interruption loses it.
//!
//! Stream text has no Group, and names may arrive interleaved (section 7.1). Its assembler
//! keeps one region for each Function Block number (section 7.1.9), and a packet touches only
//! its own region.
//!
//! In a text, zero padding ends the text, and any byte after the zeros makes the message
//! invalid. [`flex::TextAssembler`](crate::flex::TextAssembler) counts it in `invalid` and not in
//! `losses`. [`stream::TextAssembler`](crate::stream::TextAssembler) counts it in `losses`. In
//! System Exclusive and Mixed Data Set, zero is ordinary data.

mod spans;

pub use spans::{message_len, messages, prefix_len};

use crate::{Group, Ump};
use tutti_units::Losses;

/// What an assembler did with one packet.
///
/// `T` is the finished message. The [module page](self) shows all three answers in use.
///
/// M2-104 Table 9 (the Form field: Complete, Start, Continue, End) and Table 18 (System Exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step<T> {
    /// The packet is not of this assembler's kind, so handle it yourself.
    Ignored,
    /// The packet was taken, and there is no whole message yet.
    ///
    /// It started or continued a message, belonged to one being dropped, or was badly formed.
    Consumed,
    /// A message is whole.
    Complete(T),
}

/// Why an assembler could not be created with that buffer and number of regions.
///
/// More than 16 messages were asked for at once, or the buffer is too small for them.
///
/// # Examples
///
/// ```
/// use tutti_ump::assembler::CapacityError;
/// use tutti_ump::sysex7::Assembler;
///
/// // A stream has 16 Groups, so 17 messages at once cannot happen.
/// assert_eq!(
///     Assembler::boxed(8, 17).err(),
///     Some(CapacityError::TooMany { simultaneous: 17, max: 16 })
/// );
/// ```
///
/// M2-104 sections 7.8 and 7.9 (simultaneous System Exclusive 8 Stream IDs, simultaneous Mixed
/// Data Set messages) and section 2.1.2 (16 Groups).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum CapacityError {
    /// More messages at once were asked for than a stream's 16 Groups allow.
    #[error("{simultaneous} simultaneous asked for, and a stream has at most {max}")]
    TooMany {
        /// The number asked for.
        simultaneous: usize,
        /// The most an assembler allows.
        max: usize,
    },
    /// No buffer of the size asked for can be allocated.
    #[error("a buffer of {need} bytes cannot be allocated")]
    Unallocatable {
        /// The bytes asked for, `usize::MAX` if there is no such number.
        need: usize,
    },
    /// The buffer is too short for the regions.
    #[error("the buffer holds {have} bytes and the simultaneous need {need}")]
    TooLittleRoom {
        /// The buffer's length in bytes.
        have: usize,
        /// The bytes needed: the number of regions times the length of one.
        need: usize,
    },
}

/// What one entry of an assembler is doing: collecting a message (`A`), or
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
/// has and the most regions it lends.
const MAX_REGIONS: usize = 16;

/// Refuses more regions than [`MAX_REGIONS`].
pub(crate) const fn check_count(simultaneous: usize) -> Result<(), CapacityError> {
    if simultaneous > MAX_REGIONS {
        return Err(CapacityError::TooMany {
            simultaneous,
            max: MAX_REGIONS,
        });
    }
    Ok(())
}

/// An entry of the stream `key` (a SysEx8 Stream ID, an MDS id) of a Group: the slot of an
/// assembler keyed by stream.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry<K, Q> {
    pub(crate) group: Group,
    pub(crate) key: K,
    pub(crate) slot: Q,
}

impl<K: Copy, A, D> Entry<K, Slot<A, D>> {
    /// The entry once its message is lost, as [`Slot::lost`].
    pub(crate) fn lost(&self, rest: fn(&A) -> D) -> Option<Self> {
        let slot = self.slot.lost(rest)?;
        Some(Self {
            group: self.group,
            key: self.key,
            slot,
        })
    }
}

/// A caller's buffer cut into `simultaneous` slots of `region_len` bytes at its end,
/// sixteen entry slots, and the count of messages dropped whole.
///
/// A slot is a region's entry for an assembler keyed by stream (the slot index
/// is the region), or a Group's for one keyed by Group (the entry names its region).
/// The bytes before the regions are the owner's.
#[derive(Debug)]
pub(crate) struct RegionPool<B, R> {
    buffer: B,
    base: usize,
    region_len: usize,
    simultaneous: usize,
    slots: [Option<R>; MAX_REGIONS],
    /// An entry once its message is lost, if it was collecting one: an entry
    /// skipping a message already counted has none.
    lost: fn(&R) -> Option<R>,
    losses: Losses,
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, R: Copy> RegionPool<B, R> {
    /// A pool over `buffer` of `simultaneous` regions (at most sixteen) of `region_len` bytes,
    /// at the end of `buffer`.
    ///
    /// # Errors
    ///
    /// [`CapacityError`] when `simultaneous` is past sixteen or `buffer` is shorter than
    /// `simultaneous * region_len`: a pool never lends fewer regions than it was asked for.
    pub(crate) fn new(
        buffer: B,
        region_len: usize,
        simultaneous: usize,
        lost: fn(&R) -> Option<R>,
    ) -> Result<Self, CapacityError> {
        check_count(simultaneous)?;
        let room = buffer.as_ref().len();
        let need = region_len.saturating_mul(simultaneous);
        if room < need {
            return Err(CapacityError::TooLittleRoom { have: room, need });
        }
        Ok(Self::over(
            buffer,
            room - need,
            region_len,
            simultaneous,
            lost,
        ))
    }

    /// A pool of one region, all of `buffer`.
    pub(crate) fn with_one_region(buffer: B, lost: fn(&R) -> Option<R>) -> Self {
        let room = buffer.as_ref().len();
        Self::over(buffer, 0, room, 1, lost)
    }

    fn over(
        buffer: B,
        base: usize,
        region_len: usize,
        simultaneous: usize,
        lost: fn(&R) -> Option<R>,
    ) -> Self {
        Self {
            buffer,
            base,
            region_len,
            simultaneous,
            slots: [None; MAX_REGIONS],
            lost,
            losses: Losses::ZERO,
        }
    }

    /// Slot `i`'s entry.
    pub(crate) const fn slot(&self, i: usize) -> Option<R> {
        self.slots[i]
    }

    /// Every entry there is.
    pub(crate) fn entries(&self) -> impl Iterator<Item = &R> {
        self.slots.iter().flatten()
    }

    /// Slot `i` holds `entry`.
    pub(crate) fn set(&mut self, i: usize, entry: R) {
        self.slots[i] = Some(entry);
    }

    /// Slot `i`'s entry is over with its message handed on or skipped to its
    /// end: nothing is counted.
    pub(crate) fn clear(&mut self, i: usize) {
        self.slots[i] = None;
    }

    /// Slot `i`'s entry, leaving the slot empty.
    pub(crate) fn take(&mut self, i: usize) -> Option<R> {
        self.slots[i].take()
    }

    /// A message was dropped whole.
    pub(crate) fn count_drop(&mut self) {
        self.losses += Losses::lost(1);
    }

    /// Messages dropped whole.
    pub(crate) const fn losses(&self) -> Losses {
        self.losses
    }

    /// The length of a region, which is the longest message the pool holds.
    pub(crate) const fn region_len(&self) -> usize {
        self.region_len
    }

    /// How many regions the pool has.
    pub(crate) const fn simultaneous(&self) -> usize {
        self.simultaneous
    }

    /// The whole buffer.
    pub(crate) fn buffer(&self) -> &[u8] {
        self.buffer.as_ref()
    }

    /// The whole buffer, writable.
    pub(crate) fn buffer_mut(&mut self) -> &mut [u8] {
        self.buffer.as_mut()
    }

    /// Where region `region` starts in the buffer.
    pub(crate) const fn region_start(&self, region: usize) -> usize {
        self.base + region * self.region_len
    }

    /// Region `region`.
    pub(crate) fn region(&self, region: usize) -> &[u8] {
        &self.buffer.as_ref()[self.region_start(region)..][..self.region_len]
    }

    /// Region `region`, writable.
    pub(crate) fn region_mut(&mut self, region: usize) -> &mut [u8] {
        let start = self.region_start(region);
        &mut self.buffer.as_mut()[start..][..self.region_len]
    }

    /// The first slot below the region count that holds an entry `matches` accepts.
    pub(crate) fn find(&self, matches: impl Fn(&R) -> bool) -> Option<usize> {
        (0..self.simultaneous).find(|&i| self.slots[i].as_ref().is_some_and(&matches))
    }

    /// The first slot below the region count that is empty, else the first one
    /// skipping a message already counted: a new message takes a region before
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

    /// The first slot below the region count that is empty.
    pub(crate) fn free(&self) -> Option<usize> {
        (0..self.simultaneous).find(|&i| self.slots[i].is_none())
    }

    /// The first region no entry holds, `kept` naming the region an entry holds if it
    /// holds one.
    pub(crate) fn free_region(&self, kept: impl Fn(&R) -> Option<usize>) -> Option<usize> {
        (0..self.simultaneous).find(|&region| {
            !self
                .slots
                .iter()
                .flatten()
                .any(|entry| kept(entry) == Some(region))
        })
    }

    /// Slot `i`'s message ends without its `End` (another packet of its Group, or a gap upstream):
    /// counted if it was being collected, and its remaining packets are skipped silently up to its
    /// `End` or the next message's `Start` (a `Complete` ends nothing). An entry already skipping,
    /// or no entry, changes nothing.
    pub(crate) fn lose(&mut self, i: usize) {
        if let Some(entry) = self.slots[i].as_ref().and_then(self.lost) {
            self.slots[i] = Some(entry);
            self.losses += Losses::lost(1);
        }
    }

    /// A `Start` begins a message in slot `i`, or an abort `End` ends one: the
    /// entry it finds there is over, counted if it was collecting a message, and
    /// the slot is free. A `Complete` is no entry: it only `lose`s an open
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
        for i in 0..MAX_REGIONS {
            self.lose(i);
        }
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, A: Copy, D: Copy> RegionPool<B, Slot<A, D>> {
    /// The message of slot `i` is dropped whole: counted once, here, and the
    /// rest of it skipped (`rest` says how to find its end).
    pub(crate) fn drop_whole(&mut self, i: usize, rest: D) {
        self.set(i, Slot::Discarding(rest));
        self.count_drop();
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, K: Copy + PartialEq, A: Copy, D: Copy>
    RegionPool<B, Entry<K, Slot<A, D>>>
{
    /// The message of the stream `key` of `group` in slot `i` is dropped whole:
    /// counted, and the rest of it skipped (`rest` says how to find its end).
    pub(crate) fn drop_whole_key(&mut self, i: usize, group: Group, key: K, rest: D) {
        self.set_key(i, group, key, Slot::Discarding(rest));
        self.count_drop();
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, K: Copy + PartialEq, Q: Copy> RegionPool<B, Entry<K, Q>> {
    /// The region of the stream `key` of `group`.
    pub(crate) fn find_key(&self, group: Group, key: K) -> Option<usize> {
        self.find(|e| e.group == group && e.key == key)
    }

    /// Region `i` holds `slot` of the stream `key` of `group`.
    pub(crate) fn set_key(&mut self, i: usize, group: Group, key: K, slot: Q) {
        self.slots[i] = Some(Entry { group, key, slot });
    }
}
