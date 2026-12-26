//! System Exclusive 8 messages: large blocks of any bytes, cut into packets.
//!
//! A key press fits in one short message. A block of settings or samples does not. MIDI 2.0 has
//! *System Exclusive 8* (SysEx 8) for data that uses all 8 bits of each byte (M2-104 section
//! 7.8). The older [SysEx](crate::sysex7) carries only values below 128.
//!
//! # Examples
//!
//! Sending 40 bytes and reading them back:
//!
//! ```
//! use tutti_ump::Group;
//! use tutti_ump::assembler::Step;
//! use tutti_ump::sysex8::{Assembler, Packets, StreamId};
//!
//! let mut assembler = Assembler::new([0u8; 64], 64, 1).unwrap();
//! let mut done = 0;
//! for ump in Packets::new(Group::MIN, StreamId::new(0), &[0x80; 40]) {
//!     if let Step::Complete(message) = assembler.push(ump) {
//!         assert_eq!(message.payload, [0x80; 40]);
//!         done += 1;
//!     }
//! }
//! assert_eq!(done, 1);
//! ```
//!
//! [`Packets`] writes a message and [`Assembler`] reads one into a [`Message`]. Each message
//! travels under a *Stream ID*, a number that keeps it apart from others sent at the same time.
//! [`StreamIds`] hands those out for you.

use core::iter::FusedIterator;

mod stream_ids;

use stream_ids::Lease;
pub use stream_ids::{Stream, StreamIds};

use crate::Form;
use crate::assembler::{CapacityError, Entry, RegionPool, Slot, Step};
use crate::{Group, MessageType, Ump};
use tutti_units::Losses;

/// The error for a SysEx8 [`Packet`] given more than 13 data bytes.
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

/// One SysEx 8 packet: a Stream ID and up to 13 data bytes.
///
/// You meet one when you decode a [`Ump`]. To send a message, use [`Packets`].
///
/// M2-104 section 7.8 and Table 19 (System Exclusive 8 (8-Bit) Messages).
///
/// # Examples
///
/// ```
/// use tutti_ump::Form;
/// use tutti_ump::sysex8::{Packet, PacketTooLong, StreamId};
///
/// let id = StreamId::new(3);
/// let packet = Packet::new(Form::Complete, id, &[0xFF, 0]).unwrap();
/// assert_eq!((packet.stream_id(), packet.bytes()), (id, &[0xFF, 0][..]));
/// assert_eq!(Packet::new(Form::Complete, id, &[0; 14]), Err(PacketTooLong));
/// ```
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
    /// The most data bytes one packet carries: 13 (M2-104 section 7.8).
    ///
    /// The packet's `# of bytes` field also counts the Stream ID, so it goes up to 14.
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

    /// Creates a packet at place `status` of the message on `stream_id`, holding `data`.
    ///
    /// # Errors
    ///
    /// Returns [`PacketTooLong`] if `data` holds more than 13 bytes.
    ///
    /// # Examples
    ///
    /// See the example on [`Packet`].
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

    /// Creates the packet that cancels the message on `stream_id`.
    ///
    /// The receiver throws the message away. On the wire it is an `End` with `# of bytes` `0xF` and
    /// every data byte zero (M2-104 section 7.8.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Form;
    /// use tutti_ump::sysex8::{Packet, StreamId};
    ///
    /// let abort = Packet::abort(StreamId::new(0));
    /// assert!(abort.is_abort());
    /// assert_eq!((abort.form(), abort.bytes().len()), (Form::End, 0));
    /// ```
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

    /// Returns `true` if this packet cancels its message. See [`abort`](Self::abort).
    #[must_use]
    pub const fn is_abort(&self) -> bool {
        self.abort
    }

    /// Returns the packet's place in its message.
    #[must_use]
    pub const fn form(&self) -> Form {
        self.status
    }

    /// Returns the Stream ID.
    #[must_use]
    pub const fn stream_id(&self) -> StreamId {
        self.stream_id
    }

    /// Returns the data bytes, not counting the Stream ID.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.bytes.split_at(self.len as usize).0
    }
}

/// A number that tells apart the SysEx 8 messages being sent at the same time on one Group.
///
/// Every `u8` is valid. A receiver that takes `N` messages at once ([`MaxStreams`]) accepts the
/// IDs `0` to `N - 1`. See [`StreamIds`].
///
/// M2-104 section 7.8.
///
/// # Examples
///
/// Each message carries its ID:
///
/// ```
/// use tutti_ump::Form;
/// use tutti_ump::sysex8::{Packet, StreamId};
///
/// let id = StreamId::new(5);
/// let packet = Packet::new(Form::Complete, id, &[1]).unwrap();
/// assert_eq!(packet.stream_id().get(), 5);
/// ```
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
    /// Creates a Stream ID from its byte.
    ///
    /// See the example on [`StreamId`].
    #[inline]
    #[must_use]
    pub const fn new(raw: u8) -> Self {
        Self(raw)
    }

    /// Returns the byte.
    ///
    /// See the example on [`StreamId`].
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

/// How many SysEx 8 messages a receiver can take at once. 0 means it takes none.
///
/// A *Function Block*, one part of a MIDI 2.0 device, reports this as its `Max Number of SysEx 8
/// Streams` (M2-104 section 7.1.8).
///
/// # Examples
///
/// A receiver that takes two messages at once gets two IDs:
///
/// ```
/// use tutti_ump::sysex8::{MaxStreams, StreamIds};
///
/// let two = MaxStreams::new(2);
/// assert_eq!(two.get(), 2);
/// assert_eq!(StreamIds::new(two).count(), two);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct MaxStreams(u8);

impl MaxStreams {
    /// Creates a count.
    ///
    /// See the example on [`MaxStreams`].
    #[inline]
    #[must_use]
    pub const fn new(raw: u8) -> Self {
        Self(raw)
    }

    /// Returns the count.
    ///
    /// See the example on [`MaxStreams`].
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

/// A whole SysEx 8 message, as an [`Assembler`] delivers it.
///
/// The payload may hold any byte value. This crate does not interpret it.
///
/// M2-104 section 7.8.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message<'a> {
    /// The Group it arrived on: one of 16 separate streams that share a MIDI 2.0 connection.
    pub group: Group,
    /// The Stream ID the sender wrote.
    pub stream_id: StreamId,
    /// The message's bytes, not counting the Stream ID.
    pub payload: &'a [u8],
}

impl AsRef<[u8]> for Packet {
    fn as_ref(&self) -> &[u8] {
        self.bytes()
    }
}

/// The packets that send one SysEx 8 message, as an iterator of [`Ump`]s.
///
/// Up to 13 bytes make one `Complete` packet; an empty payload is one that holds the Stream ID
/// alone. A longer payload is a `Start`, any number of `Continue` and an `End`, each with 13
/// bytes but the last. Nothing is allocated, and the packets carry no timing. [`Assembler`]
/// does the reverse.
///
/// # Examples
///
/// ```
/// use tutti_ump::sysex8::{Packets, StreamId};
/// use tutti_ump::{Form, Group, Message};
///
/// let mut packets = Packets::new(Group::MIN, StreamId::new(0), &[0xFF; 14]);
/// assert_eq!(packets.len(), 2);
/// let Ok(Message::SysEx8(_, first)) = packets.next().unwrap().decode() else {
///     unreachable!()
/// };
/// assert_eq!(first.form(), Form::Start);
/// ```
///
/// # Choosing the Stream ID
///
/// No two messages being sent at once may share a Stream ID (M2-104 section 7.8, "Stream id").
/// With [`Packets::new`] that is up to you. With [`StreamIds`] it is done for you:
/// [`Stream::packets`] keeps the ID in use while the message is unfinished.
///
/// # Stopping part-way
///
/// If you stop early, the receiver still has the message open. End it with
/// [`abort`](Self::abort) or [`end`](Self::end) (M2-104 section 7.8.1). If you dropped a
/// [`Stream`]'s packets early, [`StreamIds::take_abort`] gives the cancelling packet.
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
    /// Creates the packets of `payload` as one message on `group`, under `stream_id`.
    ///
    /// # Examples
    ///
    /// See the example on [`Packets`].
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
    /// Returns the packet that cancels this message, so that the receiver discards it.
    ///
    /// Use it when the data sent so far is incomplete or unreliable. Send it after the packets
    /// already taken. A Stream ID from [`StreamIds`] becomes free again.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex8::{Packets, StreamId};
    /// use tutti_ump::{Group, Message};
    ///
    /// let mut packets = Packets::new(Group::MIN, StreamId::new(0), &[7; 20]);
    /// let _first = packets.next().unwrap();
    /// let Ok(Message::SysEx8(_, last)) = packets.abort().decode() else { unreachable!() };
    /// assert!(last.is_abort());
    /// assert_eq!(last.form(), tutti_ump::Form::End);
    /// assert!(last.bytes().is_empty());
    /// ```
    pub fn abort(mut self) -> Ump {
        self.lease = None;
        Ump::from(crate::Message::SysEx8(
            self.group,
            Packet::abort(self.stream_id),
        ))
    }

    /// Returns an empty `End` packet, which finishes the message early.
    ///
    /// Use it when what you have sent so far is a complete, valid message. Unlike
    /// [`abort`](Self::abort), the receiver keeps it. Send it after the packets already taken. A
    /// Stream ID from [`StreamIds`] becomes free again.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex8::{Packets, StreamId};
    /// use tutti_ump::{Form, Group, Message};
    ///
    /// let mut packets = Packets::new(Group::MIN, StreamId::new(0), &[7; 20]);
    /// let _first = packets.next().unwrap();
    /// let Ok(Message::SysEx8(_, last)) = packets.end().decode() else { unreachable!() };
    /// assert_eq!((last.form(), last.is_abort()), (Form::End, false));
    /// assert!(last.bytes().is_empty());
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

/// Joins arriving SysEx 8 packets back into whole messages.
///
/// Give [`push`](Self::push) every packet of the stream. A completed [`Message`] borrows the
/// assembler until the next `push`. The assembler works in a buffer you provide, and never grows
/// it or allocates.
///
/// # Examples
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::assembler::Step;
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
///
/// # Which packets make a message
///
/// A message is one `Complete` packet, or a `Start`, any number of `Continue` and an `End`, all
/// with one Group and one Stream ID. Messages with different IDs or Groups may be interleaved.
///
/// Unlike [SysEx7](crate::sysex7::Assembler), other packets in between end nothing (M2-104
/// section 7.8.1, note).
///
/// Two kinds of packet are [`Consumed`](Step::Consumed) with no other effect: one whose
/// `# of bytes` is 0, and one with `0xF` that is not an `End`. Neither is a valid packet.
///
/// # Lost messages
///
/// Each lost message is counted once in [`losses`](Self::losses), and is never delivered cut
/// short:
///
/// - A new `Start` or `Complete` on a stream drops its unfinished message. The new one is read;
///   after a `Complete`, what is left of the old one is skipped.
/// - An abort (see [`Packet::abort`]) drops the open message. With none open, nothing is counted.
///   An ordinary `End` with no data still completes a message.
/// - A `Continue` or `End` with no open message has lost its beginning. After such a
///   `Continue`, that stream is skipped up to its next `End`.
/// - A message over `max_payload` bytes, or with no free slot, is skipped up to its `End`.
///
/// At most `simultaneous` messages are open at once. A lost message that is still being skipped
/// also takes a slot, until a new message needs it. Its `End` then counts as a second loss. With
/// every slot holding an open message, each packet of a further message is counted, so
/// `losses` can exceed the number of messages lost.
#[derive(Debug)]
pub struct Assembler<B> {
    /// One region per open stream, the region's slot naming the stream.
    pool: RegionPool<B, Entry<StreamId, Slot<usize>>>,
    /// A `Complete` packet's bytes, which have no region.
    single: [u8; Packet::CAPACITY],
}

impl<B: AsRef<[u8]> + AsMut<[u8]>> Assembler<B> {
    /// Creates an assembler over your `buffer`.
    ///
    /// It takes messages of up to `max_payload` bytes, with up to `simultaneous` open at once.
    ///
    /// # Errors
    ///
    /// Returns a [`CapacityError`] if `simultaneous` is more than 16, or if `buffer` is shorter
    /// than `simultaneous * max_payload` bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex8::Assembler;
    ///
    /// assert!(Assembler::new([0; 64], 32, 2).is_ok());
    /// assert!(Assembler::new([0; 64], 32, 3).is_err());
    /// ```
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

    /// Returns the buffer size, in bytes, for `simultaneous` open messages of `max_payload` bytes.
    ///
    /// # Panics
    ///
    /// Panics if the product overflows `usize` and overflow checks are on.
    ///
    /// # Examples
    ///
    /// Sizing the buffer for two messages of 64 bytes:
    ///
    /// ```
    /// use tutti_ump::sysex8::Assembler;
    ///
    /// let room = Assembler::<Vec<u8>>::buffer_len(64, 2);
    /// assert_eq!(room, 128);
    /// assert!(Assembler::new(vec![0; room], 64, 2).is_ok());
    /// ```
    #[must_use]
    pub const fn buffer_len(max_payload: usize, simultaneous: usize) -> usize {
        max_payload * simultaneous
    }

    /// Returns how many messages have been lost since this assembler was made.
    ///
    /// See [Lost messages](Self#lost-messages) and
    /// [the rules every assembler follows](crate::assembler).
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.pool.losses()
    }

    /// Drops every open message and counts each one. The rest of each is skipped.
    ///
    /// Call it when packets were lost before reaching you, or when whatever reads the messages was
    /// reset.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::sysex8::{Assembler, Packets, StreamId};
    ///
    /// let mut assembler = Assembler::new([0; 64], 64, 1).unwrap();
    /// let mut packets = Packets::new(Group::MIN, StreamId::new(0), &[1; 20]);
    /// assembler.push(packets.next().unwrap());
    /// assembler.reset();
    /// assert_eq!(assembler.losses(), tutti_units::Losses::lost(1));
    /// ```
    pub fn reset(&mut self) {
        self.pool.reset();
    }

    /// Takes the next packet of the stream, of any kind. Never allocates.
    ///
    /// It answers [`Step::Ignored`] to anything but SysEx 8, including a Mixed Data Set packet.
    ///
    /// # Examples
    ///
    /// See the example on [`Assembler`].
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
