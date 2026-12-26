//! The Stream IDs of a System Exclusive 8 receiver (M2-104 section 7.8) and which of them a
//! sender has in use.

use core::cell::Cell;

use tutti_midi_set::Set;

use super::{MaxStreams, Packet, Packets, StreamId};
use crate::{Group, Message, Ump};

/// The most streams a receiver declares: a Function Block's SysEx 8 stream count is a byte
/// ([`MaxStreams`]), and its Stream IDs are the numbers below it.
const STREAM_COUNT_MAX: usize = u8::MAX as usize;

/// Hands out Stream IDs for the SysEx 8 messages you send to one receiver.
///
/// A receiver says how many messages it can take at once ([`MaxStreams`]). For `N` it accepts
/// the IDs `0` to `N - 1`. [`open`](Self::open) gives the lowest ID not in use, so two
/// unfinished messages never share one.
///
/// If you cannot ask the receiver, use `StreamIds::default()`: one message at a time, ID 0.
///
/// M2-104 section 7.8, "Stream id"; the count is section 7.1.8.
///
/// # Examples
///
/// ```
/// use tutti_ump::sysex8::{MaxStreams, Stream, StreamIds};
/// use tutti_ump::{Group, Message};
///
/// let ids = StreamIds::new(MaxStreams::new(2));
/// let first = ids.open().unwrap();
/// let second = ids.open().unwrap();
/// assert!(ids.open().is_none());
///
/// let wire = |s: Stream<'_>| {
///     let ump = s.packets(Group::MIN, &[1]).next().unwrap();
///     let Ok(Message::SysEx8(_, p)) = ump.decode() else { unreachable!() };
///     p.stream_id()
/// };
/// assert_eq!((wire(first).get(), wire(second).get()), (0, 1));
/// // Both messages are written: both IDs are free again.
/// assert!(ids.open().is_some());
/// ```
///
/// # When an ID is free again
///
/// An ID is free when its [`Stream`] is dropped unused. It is also free when the [`Packets`] of
/// its message are dropped finished, [aborted](Packets::abort) or
/// [ended early](Packets::end).
///
/// A message dropped part-way stays open on the receiver, so its ID stays in use. Call
/// [`take_abort`](Self::take_abort) and send what it returns (M2-104 section 7.8.1).
///
/// # Sharing
///
/// The count belongs to a whole Function Block, shared by all its Groups. The receiver tells
/// messages apart by Group and ID, so this uses fewer IDs than it could. Open one stream for
/// each source you send from.
///
/// `StreamIds` is not `Sync`; wrap it in a lock to share it between threads. It is not `Clone`
/// either, since a copy would hand out the same ID twice:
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
    used: Cell<Set<StreamId>>,
    /// The Group of the unfinished message of each Stream ID that is pending an
    /// abort; the ID stays in use until [`take_abort`](Self::take_abort).
    pending: Cell<[Option<Group>; STREAM_COUNT_MAX]>,
}

impl Default for StreamIds {
    /// The Stream IDs of a receiver whose Function Block Info has not been
    /// discovered: one stream, ID 0 (section 7.8).
    fn default() -> Self {
        Self::new(MaxStreams::new(1))
    }
}

impl StreamIds {
    /// Creates the IDs of a receiver that takes `max_streams` messages at once.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex8::{MaxStreams, StreamIds};
    ///
    /// // A receiver that takes no SysEx 8 has no ID to give.
    /// assert!(StreamIds::new(MaxStreams::new(0)).open().is_none());
    /// ```
    #[must_use]
    pub const fn new(max_streams: MaxStreams) -> Self {
        Self {
            count: max_streams,
            used: Cell::new(Set::EMPTY),
            pending: Cell::new([None; STREAM_COUNT_MAX]),
        }
    }

    /// Returns how many messages the receiver takes at once.
    #[must_use]
    pub const fn count(&self) -> MaxStreams {
        self.count
    }

    /// Returns the lowest Stream ID not in use.
    ///
    /// Returns `None` while all are in use, or if the receiver takes none.
    ///
    /// # Examples
    ///
    /// See the example on [`StreamIds`].
    pub fn open(&self) -> Option<Stream<'_>> {
        let used = self.used.get();
        let id = (0..self.count.get())
            .map(StreamId::new)
            .find(|&id| !used.contains(id))?;
        self.mark(id, true);
        Some(Stream(Lease { ids: self, id }))
    }

    /// Returns the packet that cancels a message you dropped part-way, and frees its ID.
    ///
    /// Returns the one with the lowest Stream ID, on that message's Group, or `None` if there is
    /// none. Send what it returns. [`open`](Self::open) never gives an ID that still waits for
    /// this, so call it in a loop before opening.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex8::StreamIds;
    /// use tutti_ump::{Group, Message};
    ///
    /// let ids = StreamIds::default();
    /// let mut packets = ids.open().unwrap().packets(Group::MIN, &[0; 20]);
    /// let _first = packets.next().unwrap();
    /// drop(packets); // Stopped half-way.
    /// assert!(ids.open().is_none());
    ///
    /// let Ok(Message::SysEx8(_, abort)) = ids.take_abort().unwrap().decode() else {
    ///     unreachable!()
    /// };
    /// assert!(abort.is_abort());
    /// assert!(ids.open().is_some());
    /// ```
    #[must_use = "the abort is written to the receiver; the Stream ID is free once it is taken"]
    pub fn take_abort(&self) -> Option<Ump> {
        let mut pending = self.pending.get();
        let id = (0..self.count.get())
            .find(|&i| pending[usize::from(i)].is_some())
            .map(StreamId::new)?;
        let group = pending[usize::from(id.get())].take()?;
        self.pending.set(pending);
        self.mark(id, false);
        Some(Ump::from(Message::SysEx8(group, Packet::abort(id))))
    }

    fn mark(&self, id: StreamId, on: bool) {
        let mut used = self.used.get();
        if on {
            used.insert(id);
        } else {
            used.remove(id);
        }
        self.used.set(used);
    }
}

/// One Stream ID kept from a [`StreamIds`]: freed when dropped, unless
/// [`keep`](Self::keep) turns it into a pending abort.
#[derive(Debug)]
pub(super) struct Lease<'a> {
    ids: &'a StreamIds,
    id: StreamId,
}

impl Lease<'_> {
    /// The kept Stream ID.
    pub(super) const fn id(&self) -> StreamId {
        self.id
    }

    /// The message of this ID was left open on `group`: the ID stays in use
    /// and has an abort pending.
    pub(super) fn keep(self, group: Group) {
        let mut pending = self.ids.pending.get();
        pending[usize::from(self.id.get())] = Some(group);
        self.ids.pending.set(pending);
        core::mem::forget(self);
    }
}

impl Drop for Lease<'_> {
    /// An ID dropped unused, or whose message was written, is free again.
    fn drop(&mut self) {
        self.ids.mark(self.id, false);
    }
}

/// One Stream ID taken from a [`StreamIds`], ready for one message.
///
/// Holding it means the receiver accepts this ID and no other message uses it.
/// [`packets`](Self::packets) consumes it, so it serves one message.
///
/// M2-104 section 7.8.
///
/// ```compile_fail,E0382
/// use tutti_ump::Group;
/// use tutti_ump::sysex8::StreamIds;
///
/// let ids = StreamIds::default();
/// let stream = ids.open().unwrap();
/// let _first = stream.packets(Group::MIN, &[1]);
/// let _second = stream.packets(Group::MIN, &[2]);
/// ```
///
/// It cannot be copied:
///
/// ```compile_fail,E0599
/// use tutti_ump::sysex8::StreamIds;
///
/// let ids = StreamIds::default();
/// let stream = ids.open().unwrap();
/// let _copy = stream.clone();
/// ```
///
/// And it cannot outlive its `StreamIds`:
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
    /// Returns the packets of one message on this stream, sent on `group`.
    ///
    /// `payload` is the bytes after the Stream ID. See
    /// [When an ID is free again](StreamIds#when-an-id-is-free-again).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex8::StreamIds;
    /// use tutti_ump::Group;
    ///
    /// let ids = StreamIds::default();
    /// let packets = ids.open().unwrap().packets(Group::MIN, &[0; 20]);
    /// assert_eq!(packets.len(), 2);
    /// ```
    pub fn packets(self, group: Group, payload: &'a [u8]) -> Packets<'a> {
        Packets::leased(group, self.0, payload)
    }
}
