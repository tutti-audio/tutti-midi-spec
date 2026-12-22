//! System Exclusive 8 (SysEx 8) messages, which carry 8-bit data (M2-104 section 7.8):
//! [`Message`] is a complete message, [`Packets`] writes one as packets, and [`Assembler`]
//! reads packets back into one.

use core::iter::FusedIterator;

mod stream_ids;

use stream_ids::Lease;
pub use stream_ids::{Stream, StreamIds};

use crate::Form;
use crate::assembler::{CapacityError, Entry, RegionPool, Slot, Step};
use crate::{Group, MessageType, Ump};
use tutti_units::Losses;

/// More than 13 data bytes: the data is not a [`Packet`].
///
/// M2-104 section 7.8 (the `# of bytes` field of a System Exclusive 8 UMP).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a SysEx8 packet holds at most 13 bytes")]
pub struct PacketTooLong;

#[cfg(feature = "serde")]
impl TryFrom<(Form, StreamId, u8, [u8; 13])> for Packet {
    type Error = crate::sysex7::FieldsError;

    fn try_from(
        (status, stream_id, len, bytes): (Form, StreamId, u8, [u8; 13]),
    ) -> Result<Self, Self::Error> {
        if len == ABORT_LEN && status == Form::End && bytes.iter().all(|&b| b == 0) {
            return Ok(Self::abort(stream_id));
        }
        if usize::from(len) > Self::CAPACITY {
            return Err(crate::sysex7::FieldsError::TooLong {
                max: Self::CAPACITY as u8,
            });
        }
        if bytes[usize::from(len)..].iter().any(|&b| b != 0) {
            return Err(crate::sysex7::FieldsError::NotZeroPadded);
        }
        Ok(Self {
            status,
            stream_id,
            len,
            abort: false,
            bytes,
        })
    }
}

#[cfg(feature = "serde")]
impl From<Packet> for (Form, StreamId, u8, [u8; 13]) {
    fn from(packet: Packet) -> Self {
        let len = if packet.abort { ABORT_LEN } else { packet.len };
        (packet.status, packet.stream_id, len, packet.bytes)
    }
}

/// One System Exclusive 8 packet: a stream id and up to 13 data bytes.
///
/// M2-104 section 7.8 and Table 19 (System Exclusive 8 (8-Bit) Messages).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(
        try_from = "(Form, StreamId, u8, [u8; 13])",
        into = "(Form, StreamId, u8, [u8; 13])"
    )
)]
pub struct Packet {
    status: Form,
    stream_id: StreamId,
    len: u8,
    abort: bool,
    bytes: [u8; Self::CAPACITY],
}

/// The `# of bytes` of an abort `End` (section 7.8.1), which the serialized form
/// keeps as the length.
#[cfg(feature = "serde")]
const ABORT_LEN: u8 = 0xF;

impl Packet {
    /// The most data bytes a packet carries after its Stream ID: 13 of the 14 bytes `# of bytes`
    /// counts (M2-104 section 7.8).
    pub const CAPACITY: usize = 13;

    /// The packet of the first 13 (or fewer) of `payload`, and the bytes after
    /// them.
    pub(crate) fn take(started: bool, stream_id: StreamId, payload: &[u8]) -> (Self, &[u8]) {
        let (chunk, rest) = payload.split_at(payload.len().min(Self::CAPACITY));
        let mut bytes = [0; Self::CAPACITY];
        bytes[..chunk.len()].copy_from_slice(chunk);
        let packet = Self {
            status: Form::new(started, !rest.is_empty()),
            stream_id,
            len: chunk.len() as u8,
            abort: false,
            bytes,
        };
        (packet, rest)
    }

    /// The packet of `status`, `stream_id` and `data`.
    ///
    /// # Errors
    ///
    /// [`PacketTooLong`] for more than 13 data bytes.
    pub fn new(status: Form, stream_id: StreamId, data: &[u8]) -> Result<Self, PacketTooLong> {
        if data.len() > Self::CAPACITY {
            return Err(PacketTooLong);
        }
        let mut bytes = [0; Self::CAPACITY];
        bytes[..data.len()].copy_from_slice(data);
        Ok(Self {
            status,
            stream_id,
            len: data.len() as u8,
            abort: false,
            bytes,
        })
    }

    /// The abort of `stream_id`'s message (section 7.8.1): an `End` with `# of
    /// bytes` `0xF` and all data bytes zero.
    #[must_use]
    pub const fn abort(stream_id: StreamId) -> Self {
        Self {
            status: Form::End,
            stream_id,
            len: 0,
            abort: true,
            bytes: [0; Self::CAPACITY],
        }
    }

    /// Whether this is the abort of its stream's message (section 7.8.1).
    #[must_use]
    pub const fn is_abort(&self) -> bool {
        self.abort
    }

    /// The packet's role.
    #[must_use]
    pub const fn form(&self) -> Form {
        self.status
    }

    /// The stream id.
    #[must_use]
    pub const fn stream_id(&self) -> StreamId {
        self.stream_id
    }

    /// The valid data bytes, after the stream id.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.bytes.split_at(self.len as usize).0
    }
}

/// Identifies one SysEx 8 message among those in progress on a Group (M2-104 section
/// 7.8). Any `u8` is valid. A receiver of `N` streams takes `0` to `N - 1`
/// ([`MaxStreams`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct StreamId(u8);

impl tutti_midi_set::Slot for StreamId {
    type Bits = [u128; 2];

    const SLOTS: [u128; 2] = [u128::MAX; 2];

    fn position(self) -> u8 {
        self.get()
    }

    fn from_position(slot: u8) -> Option<Self> {
        Some(StreamId::new(slot))
    }
}

impl StreamId {
    /// The Stream ID `raw`.
    #[inline]
    #[must_use]
    pub const fn new(raw: u8) -> Self {
        Self(raw)
    }

    /// The Stream ID byte.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl From<StreamId> for u8 {
    fn from(id: StreamId) -> Self {
        id.0
    }
}

/// How many SysEx 8 messages a Function Block can receive at once (`Max Number of SysEx 8
/// Streams`, M2-104 section 7.1.8). 0 means it receives none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct MaxStreams(u8);

impl MaxStreams {
    /// The count `raw`.
    #[inline]
    #[must_use]
    pub const fn new(raw: u8) -> Self {
        Self(raw)
    }

    /// The count byte.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl From<MaxStreams> for u8 {
    fn from(count: MaxStreams) -> Self {
        count.0
    }
}

/// A System Exclusive 8 message (section 7.8), as returned by an [`Assembler`]: the Group
/// and Stream ID it travelled on, and `payload`, the message's bytes after the Stream ID.
/// This crate does not interpret the payload.
///
/// Any byte value is data: that is the point of SysEx8. The Stream ID is the
/// byte the sender wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message<'a> {
    /// The Group it travelled on.
    pub group: Group,
    /// The stream it was on: messages of different streams interleave.
    pub stream_id: StreamId,
    /// The message's bytes after the Stream ID.
    pub payload: &'a [u8],
}

impl AsRef<[u8]> for Packet {
    fn as_ref(&self) -> &[u8] {
        self.bytes()
    }
}

/// The packets of one SysEx 8 message (section 7.8) on a Stream ID the caller
/// chose.
///
/// Several SysEx 8 messages can be in progress at once, each on its own Stream ID (section
/// 7.8, "Stream id"). If you choose IDs yourself with [`Packets::new`], make sure no two
/// open messages share one; or take IDs from [`StreamIds`], which does that for you, and
/// the packets of [`Stream::packets`] keep their ID in use while the message is open.
///
/// A payload of up to 13 bytes is one `Complete` packet (an empty one is a
/// `Complete` that holds the Stream ID alone, `# of bytes` 1). A longer one is
/// a `Start`, any number of `Continue`, then an `End`, each carrying 13 bytes
/// but the last, which carries one to 13. The packets carry no timing and
/// nothing is allocated. [`Assembler`] is the inverse.
///
/// If you stop writing a message part-way, the receiver still has it open: end it with
/// [`abort`](Self::abort) or [`end`](Self::end) (section 7.8.1). For a
/// message from a [`StreamIds`] stream, [`StreamIds::take_abort`] gives the packet that
/// cancels it.
///
/// ```
/// use tutti_ump::{Message, Group};
/// use tutti_ump::Form;
///
/// use tutti_ump::sysex8::{Packets, StreamId};
///
/// let mut packets = Packets::new(Group::MIN, StreamId::new(0), &[0xFF; 14]);
/// assert_eq!(packets.len(), 2);
/// let Ok(tutti_ump::Message::SysEx8(_, first)) = packets.next().unwrap().decode() else {
///     unreachable!()
/// };
/// assert_eq!(first.form(), Form::Start);
/// ```
#[derive(Debug)]
#[must_use = "packets are written by iterating"]
pub struct Packets<'a> {
    stream_id: StreamId,
    group: Group,
    rest: &'a [u8],
    /// Whether a packet has been yielded, so an empty payload is one packet.
    started: bool,
    /// The Stream ID in use of a [`StreamIds`], when it gave this message its ID.
    lease: Option<Lease<'a>>,
}

impl<'a> Packets<'a> {
    /// The packets of `payload` (the bytes after the Stream ID) as one message of
    /// `stream_id` on `group`.
    pub const fn new(group: Group, stream_id: StreamId, payload: &'a [u8]) -> Self {
        Self {
            stream_id,
            group,
            rest: payload,
            started: false,
            lease: None,
        }
    }

    /// The packets of `payload` on the Stream ID `lease` holds.
    fn leased(group: Group, lease: Lease<'a>, payload: &'a [u8]) -> Self {
        Self {
            stream_id: lease.id(),
            group,
            rest: payload,
            started: false,
            lease: Some(lease),
        }
    }
}

impl Drop for Packets<'_> {
    /// A leased message dropped part-way is open on the receiver: its ID is
    /// pending an abort. Any other leased message frees its ID.
    fn drop(&mut self) {
        if self.started
            && !self.rest.is_empty()
            && let Some(lease) = self.lease.take()
        {
            lease.keep(self.group);
        }
    }
}

impl Iterator for Packets<'_> {
    type Item = Ump;

    fn next(&mut self) -> Option<Ump> {
        if self.started && self.rest.is_empty() {
            return None;
        }
        let (packet, rest) = Packet::take(self.started, self.stream_id, self.rest);
        self.rest = rest;
        self.started = true;
        Some(Ump::from(crate::Message::SysEx8(self.group, packet)))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = match (self.started, self.rest.len()) {
            (true, 0) => 0,
            (_, len) => len.div_ceil(Packet::CAPACITY).max(1),
        };
        (n, Some(n))
    }
}

impl Packets<'_> {
    /// Returns the packet that cancels this message: use it when the data sent so far is
    /// incomplete or unreliable, and the receiver discards the message. Send it after the
    /// packets yielded so far. It is an End with all data bytes zero and `# of bytes`
    /// `0xF` (section 7.8.1). A leased Stream ID is free again.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Form;
    /// use tutti_ump::sysex8::{Packets, StreamId};
    /// use tutti_ump::{Message, Group};
    ///
    /// let mut packets = Packets::new(Group::MIN, StreamId::new(0), &[7; 20]);
    /// let _first = packets.next().unwrap();
    /// let Ok(Message::SysEx8(_, abort)) = packets.abort().decode() else { unreachable!() };
    /// assert_eq!(abort.form(), Form::End);
    /// assert!(abort.bytes().is_empty());
    /// ```
    pub fn abort(mut self) -> Ump {
        self.lease = None;
        Ump::from(crate::Message::SysEx8(
            self.group,
            Packet::abort(self.stream_id),
        ))
    }

    /// Returns an `End` packet with no data: use it to finish the message early when the
    /// data sent so far is complete and valid. Send it after the packets yielded so far.
    /// It has all data bytes zero and `# of bytes` `0x1`, the Stream ID alone (section
    /// 7.8.1). A leased Stream ID is free again.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Form;
    /// use tutti_ump::sysex8::{Packets, StreamId};
    /// use tutti_ump::{Message, Group};
    ///
    /// let mut packets = Packets::new(Group::MIN, StreamId::new(0), &[7; 20]);
    /// let _first = packets.next().unwrap();
    /// let Ok(Message::SysEx8(_, end)) = packets.end().decode() else { unreachable!() };
    /// assert_eq!(end.form(), Form::End);
    /// assert!(end.bytes().is_empty());
    /// ```
    pub fn end(mut self) -> Ump {
        self.lease = None;
        // An End with no data bytes: `# of bytes` 1, the Stream ID alone.
        let (packet, _) = Packet::take(true, self.stream_id, &[]);
        Ump::from(crate::Message::SysEx8(self.group, packet))
    }
}

impl ExactSizeIterator for Packets<'_> {}
impl FusedIterator for Packets<'_> {}

/// Reassembles System Exclusive 8 packets (section 7.8) that
/// [`Packets`] writes into whole messages, in a buffer the caller owns
/// and that is never grown. It allocates nothing.
///
/// A consumer feeds every UMP of its stream to [`push`](Self::push). The
/// assembler reads the System Exclusive 8 packets and answers
/// [`Step::Ignored`] to the rest (a Mixed Data Set UMP included). A
/// completed message borrows the assembler until the next `push`.
///
/// # Rules (section 7.8 and 7.8.1)
///
/// - **A message is a `Complete` packet, or a `Start`, any number of
///   `Continue` and an `End`,** all of one Group and one Stream ID. Streams
///   of one Group, and Groups, interleave freely, and so do other UMPs: the
///   section 7.8.1 note lifts the prohibition SysEx7 has, so no other UMP
///   ends a message.
/// - **A message whose stream sees a `Start` or a `Complete` before its `End`
///   is dropped, counted,** and the new packet is read as it stands; a
///   `Complete` leaves the region skipping the dropped message's tail.
/// - **A `Continue` or `End` with no open message on its stream is a lost
///   message, counted once:** a `Continue` skips the stream's packets up to
///   the next `End`.
/// - **An `End` with `# of bytes` 0xF aborts the stream's message** (section
///   7.8.1): the open message is dropped, counted; an abort with nothing open
///   counts nothing, the sender having cancelled it. An `End` whose `# of
///   bytes` is 1 is a normal one with no data.
/// - **A packet whose `# of bytes` is 0, or 0xF outside an `End`,** is not a
///   packet (section 7.8): it is [`Step::Consumed`] and has no other
///   effect.
/// - **Over capacity the whole message is dropped,** never cut: more than
///   `max_payload` bytes, or no free region. Its remaining packets are skipped
///   up to its `End`, uncounted.
///
/// At most `simultaneous` messages are open at once (at most sixteen); a lost
/// message that is still being skipped holds one too, which a new message
/// takes when no region is free (the skipped message's `End`, arriving after,
/// then counts as a lost head of its own). When every region holds an open
/// message, a packet of a message with no region is counted on its own, so
/// [`dropped`](Self::dropped) can exceed the messages lost.
///
/// ```
/// use tutti_ump::{Group};
/// use tutti_ump::assembler::Step;
///
/// use tutti_ump::sysex8::{Assembler, Packets, StreamId};
///
/// let mut assembler = Assembler::new([0u8; 64], 64, 1).unwrap();
/// let mut done = 0;
/// for ump in Packets::new(Group::MIN, StreamId::new(0), &[0x80; 40]) {
///     if let Step::Complete(whole) = assembler.push(ump) {
///         assert_eq!((whole.stream_id.get(), whole.payload), (0, &[0x80; 40][..]));
///         done += 1;
///     }
/// }
/// assert_eq!(done, 1);
/// ```
#[derive(Debug)]
pub struct Assembler<B> {
    /// One region per open stream, the region's slot naming the stream.
    pool: RegionPool<B, Entry<StreamId, Slot<usize>>>,
    /// A `Complete` packet's bytes, which have no region.
    single: [u8; Packet::CAPACITY],
}

impl<B: AsRef<[u8]> + AsMut<[u8]>> Assembler<B> {
    /// An assembler over `buffer` for messages of up to `max_payload` bytes after
    /// the Stream ID, with up to `simultaneous` open at once (at most sixteen). It
    /// needs `simultaneous * max_payload` bytes.
    ///
    /// # Errors
    ///
    /// [`CapacityError`] for more than sixteen regions, or a buffer shorter than
    /// `simultaneous * max_payload`.
    pub fn new(buffer: B, max_payload: usize, simultaneous: usize) -> Result<Self, CapacityError> {
        let pool = RegionPool::new(
            buffer,
            max_payload,
            simultaneous,
            |e: &Entry<StreamId, Slot<usize>>| e.lost(|_| ()),
        )?;
        Ok(Self {
            pool,
            single: [0; Packet::CAPACITY],
        })
    }

    /// The buffer length that holds `simultaneous` open messages of `max_payload`
    /// bytes.
    #[must_use]
    pub const fn buffer_len(max_payload: usize, simultaneous: usize) -> usize {
        max_payload * simultaneous
    }

    /// Messages lost since this assembler was made, each counted once, when it
    /// is lost, however it broke (see [the rules every assembler
    /// follows](crate#assemblers)): over capacity, interrupted by a new `Start`
    /// or `Complete` on their stream, aborted (section 7.8.1), missing their
    /// `Start`, open at a [`reset`](Self::reset), or found no region.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.pool.dropped()
    }

    /// An upstream queue dropped UMPs after the ones just pushed, or the
    /// consumer was reset: drop every open message, counted once each; the
    /// rest of each is skipped uncounted.
    pub fn reset(&mut self) {
        self.pool.reset();
    }

    /// Take in one UMP of the stream, whatever it is. Never allocates.
    pub fn push(&mut self, ump: Ump) -> Step<Message<'_>> {
        match ump.decode() {
            Ok(crate::Message::SysEx8(group, p)) if p.is_abort() => {
                self.abort(group, p.stream_id());
                Step::Consumed
            }
            Ok(crate::Message::SysEx8(group, p)) => self.packet(group, &p),
            // Status 0 to 3 of type 5 with a `# of bytes` that is no count.
            Err(_) if ump.message_type() == MessageType::Data && ump.status_nibble() <= 0x3 => {
                Step::Consumed
            }
            _ => Step::Ignored,
        }
    }

    fn find(&self, group: Group, stream_id: StreamId) -> Option<usize> {
        self.pool.find_key(group, stream_id)
    }

    fn set(&mut self, i: usize, group: Group, stream_id: StreamId, slot: Slot<usize>) {
        self.pool.set_key(i, group, stream_id, slot);
    }

    /// The stream's message ends with an abort `End`: counted if it was being
    /// collected. The sender cancelled it, so an abort with nothing open
    /// counts nothing, and the stream has nothing left to skip.
    fn abort(&mut self, group: Group, stream_id: StreamId) {
        if let Some(i) = self.find(group, stream_id) {
            self.pool.supersede(i);
        }
    }

    fn packet(&mut self, group: Group, p: &Packet) -> Step<Message<'_>> {
        let stream_id = p.stream_id();
        let bytes = p.bytes();
        match p.form() {
            Form::Complete => {
                if let Some(i) = self.find(group, stream_id) {
                    self.pool.lose(i);
                }
                if bytes.len() > self.pool.region_len() {
                    self.pool.count_drop();
                    return Step::Consumed;
                }
                self.single[..bytes.len()].copy_from_slice(bytes);
                Step::Complete(Message {
                    group,
                    stream_id,
                    payload: &self.single[..bytes.len()],
                })
            }
            Form::Start => {
                let i = self.find(group, stream_id);
                if let Some(i) = i {
                    self.pool.supersede(i);
                }
                let Some(i) = i.or_else(|| self.pool.reclaimable()) else {
                    self.pool.count_drop();
                    return Step::Consumed;
                };
                self.set(i, group, stream_id, Slot::Assembling(0));
                self.extend(i, group, stream_id, 0, bytes);
                Step::Consumed
            }
            Form::Continue => {
                match self.find(group, stream_id) {
                    Some(i) => {
                        if let Some(Entry {
                            slot: Slot::Assembling(len),
                            ..
                        }) = self.pool.slot(i)
                        {
                            self.extend(i, group, stream_id, len, bytes);
                        }
                    }
                    None => self.orphan(group, stream_id),
                }
                Step::Consumed
            }
            Form::End => {
                let Some(i) = self.find(group, stream_id) else {
                    self.pool.count_drop();
                    return Step::Consumed;
                };
                match self.pool.slot(i) {
                    Some(Entry {
                        slot: Slot::Assembling(len),
                        ..
                    }) => {
                        self.extend(i, group, stream_id, len, bytes);
                        let Some(Entry {
                            slot: Slot::Assembling(len),
                            ..
                        }) = self.pool.slot(i)
                        else {
                            self.pool.clear(i);
                            return Step::Consumed;
                        };
                        self.pool.clear(i);
                        Step::Complete(Message {
                            group,
                            stream_id,
                            payload: &self.pool.region(i)[..len],
                        })
                    }
                    _ => {
                        self.pool.clear(i);
                        Step::Consumed
                    }
                }
            }
        }
    }

    /// A `Continue` with no message open: counted, and its stream skipped to
    /// the `End` if a region is free to remember it.
    fn orphan(&mut self, group: Group, stream_id: StreamId) {
        self.pool.count_drop();
        if let Some(i) = self.pool.free() {
            self.set(i, group, stream_id, Slot::Discarding(()));
        }
    }

    /// Append `bytes` to the message of `len` bytes in region `i`, or drop it
    /// whole past capacity.
    fn extend(&mut self, i: usize, group: Group, stream_id: StreamId, len: usize, bytes: &[u8]) {
        if len + bytes.len() > self.pool.region_len() {
            self.pool.drop_whole_key(i, group, stream_id, ());
            return;
        }
        self.pool.region_mut(i)[len..len + bytes.len()].copy_from_slice(bytes);
        self.set(i, group, stream_id, Slot::Assembling(len + bytes.len()));
    }
}
