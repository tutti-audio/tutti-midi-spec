//! The Stream IDs of a System Exclusive 8 receiver (M2-104 section 7.8) and which of them a
//! sender has in use.

use core::cell::Cell;

use super::{MaxStreams, Packet, Packets, StreamId};
use crate::{Message, MidiGroup, Ump};

/// The most streams a receiver declares: a Function Block's SysEx 8 stream count is a byte
/// ([`MaxStreams`]), and its Stream IDs are the numbers below it.
const STREAM_COUNT_MAX: usize = u8::MAX as usize;

/// A set of Stream IDs as a 256-bit map: one bit per `u8`.
#[derive(Clone, Copy, Debug)]
struct InUse([u64; 4]);

impl InUse {
    const EMPTY: Self = Self([0; 4]);

    /// The word and the bit of `id` in it.
    fn slot(id: StreamId) -> (usize, u64) {
        let raw = id.get();
        (usize::from(raw / 64), 1 << (raw % 64))
    }

    fn contains(self, id: StreamId) -> bool {
        let (word, bit) = Self::slot(id);
        self.0[word] & bit != 0
    }

    fn set(&mut self, id: StreamId, on: bool) {
        let (word, bit) = Self::slot(id);
        if on {
            self.0[word] |= bit;
        } else {
            self.0[word] &= !bit;
        }
    }
}

/// The Stream IDs of a SysEx 8 receiver (M2-104 section 7.8, "Stream id") and
/// which of them are in use: the only source of a [`Stream`], so the only
/// source of a Stream ID a sender writes.
///
/// A receiver that declares `N` simultaneous streams (the `Max Number of
/// SysEx 8 Streams` of its Function Block Info, section 7.1.8) takes the
/// Stream IDs `0` to `N - 1`. `1` is one stream, ID 0, and `0` is a receiver
/// that takes no System Exclusive 8 at all: [`open`](Self::open) never
/// succeeds. A sender that cannot discover the receiver
/// ([`default`](Self::default)) sends one stream at a time, ID 0.
/// [`open`](Self::open) hands out the lowest free ID and answers `None` while
/// all are in use, so two messages never share an ID. A merger opens one
/// stream per source it is writing, all from the one `StreamIds` of its
/// receiver.
///
/// An ID is in use from [`open`](Self::open) until its [`Stream`] is dropped
/// unused, or the [`Packets`] of its message is dropped finished,
/// [aborted](Packets::abort) or [ended early](Packets::end_early). A message
/// dropped part-way owes the abort of section 7.8.1: its ID stays in use
/// until [`take_abort`](Self::take_abort).
///
/// The count is the Function Block's, shared by all its Groups: with the
/// receiver keying messages by Group and ID, that only uses fewer IDs than
/// allowed. The allocator is single-threaded (`Cell`, so not `Sync`); a
/// merger over several threads needs its own lock.
///
/// ```
/// use tutti_ump::{Message, MidiGroup};
/// use tutti_ump::sysex8::{MaxStreams, Stream, StreamIds};
///
/// let ids = StreamIds::new(MaxStreams::new(2));
/// let first = ids.open().unwrap();
/// let second = ids.open().unwrap();
/// assert!(ids.open().is_none());
/// let wire = |s: Stream<'_>| {
///     let ump = s.packets(MidiGroup::MIN, &[1]).next().unwrap();
///     let Ok(Message::SysEx8(_, p)) = ump.decode() else { unreachable!() };
///     p.stream_id()
/// };
/// assert_eq!((wire(first).get(), wire(second).get()), (0, 1));
/// // Both messages are written: both IDs are free again.
/// assert!(ids.open().is_some());
/// ```
///
/// It is neither `Clone` nor `Copy`: a copy would duplicate which IDs are in
/// use and hand the same one out twice.
///
/// ```compile_fail,E0599
/// use tutti_ump::sysex8::StreamIds;
///
/// let ids = StreamIds::default();
/// let copy = ids.clone();
/// ```
#[derive(Debug)]
pub struct StreamIds {
    /// The streams the receiver takes.
    count: MaxStreams,
    /// The Stream IDs in use.
    used: Cell<InUse>,
    /// The Group of the unfinished message of each Stream ID that is owed an
    /// abort; the ID stays in use until [`take_abort`](Self::take_abort).
    owed: Cell<[Option<MidiGroup>; STREAM_COUNT_MAX]>,
}

impl Default for StreamIds {
    /// The Stream IDs of a receiver whose Function Block Info has not been
    /// discovered: one stream, ID 0 (section 7.8).
    fn default() -> Self {
        Self::new(MaxStreams::new(1))
    }
}

impl StreamIds {
    /// The Stream IDs of a receiver that declared `max_streams` simultaneous
    /// SysEx 8 streams in its Function Block Info: `0` takes none, `1` takes
    /// one, `N` takes `N`.
    #[must_use]
    pub const fn new(max_streams: MaxStreams) -> Self {
        Self {
            count: max_streams,
            used: Cell::new(InUse::EMPTY),
            owed: Cell::new([None; STREAM_COUNT_MAX]),
        }
    }

    /// How many streams the receiver takes; the Stream IDs are `0` to one
    /// less.
    #[must_use]
    pub const fn count(&self) -> MaxStreams {
        self.count
    }

    /// Take the lowest free Stream ID, or `None` while all are in use (or the
    /// receiver takes none).
    pub fn open(&self) -> Option<Stream<'_>> {
        let used = self.used.get();
        let id = (0..self.count.get())
            .map(StreamId::new)
            .find(|&id| !used.contains(id))?;
        self.mark(id, true);
        Some(Stream(Lease { ids: self, id }))
    }

    /// The abort (section 7.8.1: an End with `# of bytes` `0xF`) of the lowest
    /// Stream ID whose message was dropped part-way, on that message's Group,
    /// or `None` when none is owed. Taking it frees the ID: the caller writes
    /// what it returns. A sender drains this before [`open`](Self::open), or
    /// in a loop, because [`open`](Self::open) never hands out an ID that is
    /// owed an abort.
    #[must_use = "the abort is written to the receiver; the Stream ID is free once it is taken"]
    pub fn take_abort(&self) -> Option<Ump> {
        let mut owed = self.owed.get();
        let id = (0..self.count.get())
            .find(|&i| owed[usize::from(i)].is_some())
            .map(StreamId::new)?;
        let group = owed[usize::from(id.get())].take()?;
        self.owed.set(owed);
        self.mark(id, false);
        Some(Ump::from(Message::SysEx8(group, Packet::abort(id))))
    }

    fn mark(&self, id: StreamId, on: bool) {
        let mut used = self.used.get();
        used.set(id, on);
        self.used.set(used);
    }
}

/// One Stream ID held from a [`StreamIds`]: freed when dropped, unless
/// [`keep`](Self::keep) turns it into an owed abort.
#[derive(Debug)]
pub(super) struct Lease<'a> {
    ids: &'a StreamIds,
    id: StreamId,
}

impl Lease<'_> {
    /// The held Stream ID.
    pub(super) const fn id(&self) -> StreamId {
        self.id
    }

    /// The message of this ID was left open on `group`: the ID stays in use
    /// and is owed an abort.
    pub(super) fn keep(self, group: MidiGroup) {
        let mut owed = self.ids.owed.get();
        owed[usize::from(self.id.get())] = Some(group);
        self.ids.owed.set(owed);
        core::mem::forget(self);
    }
}

impl Drop for Lease<'_> {
    /// An ID dropped unused, or whose message was written, is free again.
    fn drop(&mut self) {
        self.ids.mark(self.id, false);
    }
}

/// One Stream ID taken from a [`StreamIds`]: the proof that the ID is one the
/// receiver takes and that no other message is using it. It borrows its
/// allocator, and [`packets`](Self::packets) consumes it.
///
/// ```compile_fail,E0382
/// use tutti_ump::MidiGroup;
/// use tutti_ump::sysex8::StreamIds;
///
/// let ids = StreamIds::default();
/// let stream = ids.open().unwrap();
/// let _first = stream.packets(MidiGroup::MIN, &[1]);
/// let _second = stream.packets(MidiGroup::MIN, &[2]);
/// ```
///
/// ```compile_fail,E0599
/// use tutti_ump::sysex8::StreamIds;
///
/// let ids = StreamIds::default();
/// let stream = ids.open().unwrap();
/// let _copy = stream.clone();
/// ```
///
/// ```compile_fail,E0597
/// use tutti_ump::sysex8::StreamIds;
///
/// let stream = {
///     let ids = StreamIds::default();
///     ids.open().unwrap()
/// };
/// drop(stream);
/// ```
#[derive(Debug)]
pub struct Stream<'a>(Lease<'a>);

impl<'a> Stream<'a> {
    /// `payload` (the bytes after the Stream ID) as the [`Packets`] of one
    /// message of this stream on `group`. The ID is in use until the packets
    /// are dropped having written every packet, or
    /// [`abort`](Packets::abort) or [`end_early`](Packets::end_early) ends the
    /// message. Dropped part-way, the message is open on the receiver: its ID
    /// stays in use and is owed an abort, which [`StreamIds::take_abort`]
    /// gives (section 7.8.1).
    pub fn packets(self, group: MidiGroup, payload: &'a [u8]) -> Packets<'a> {
        Packets::leased(group, self.0, payload)
    }
}
