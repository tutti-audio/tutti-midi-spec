//! System Exclusive: a checked complete message, and the one reassembler of
//! SysEx7 packets into such messages.

use core::iter::FusedIterator;

mod form;

pub use form::Form;

use alloc::boxed::Box;

use crate::assembler::{LaneCountError, LanePool, Slot, Step};

use crate::{MessageType, MidiGroup, Ump};
use tutti_midi1::U7;
use tutti_units::Losses;

/// One System Exclusive (7-bit) packet: up to 6 data bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "(Form, u8, [U7; 6])", into = "(Form, u8, [U7; 6])")
)]
pub struct Packet {
    status: Form,
    len: u8,
    bytes: [U7; 6],
}

/// Why the data is not a [`Packet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum PacketError {
    /// More than 6 data bytes.
    #[error("a SysEx7 packet holds at most 6 bytes")]
    TooLong,
    /// A byte of 128 or more.
    #[error("a SysEx7 packet's bytes are 7-bit")]
    NotSevenBit,
}

/// Why the serialized fields of a SysEx7 or SysEx8 packet are refused.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum FieldsError {
    /// The length is above the packet's capacity of `max` bytes.
    #[error("a SysEx packet of this kind holds at most {max} bytes")]
    TooLong {
        /// The most bytes the packet holds.
        max: u8,
    },
    /// A byte past the length is not zero.
    #[error("a SysEx packet's bytes past its length are zero")]
    NotZeroPadded,
}

// The serde form of a packet is its fields as stored; a length above the
// packet's capacity is refused on the way in.
#[cfg(feature = "serde")]
impl TryFrom<(Form, u8, [U7; 6])> for Packet {
    type Error = FieldsError;

    fn try_from((status, len, bytes): (Form, u8, [U7; 6])) -> Result<Self, Self::Error> {
        if len > 6 {
            return Err(FieldsError::TooLong { max: 6 });
        }
        if bytes[usize::from(len)..].iter().any(|b| b.get() != 0) {
            return Err(FieldsError::NotZeroPadded);
        }
        Ok(Self { status, len, bytes })
    }
}

#[cfg(feature = "serde")]
impl From<Packet> for (Form, u8, [U7; 6]) {
    fn from(packet: Packet) -> Self {
        (packet.status, packet.len, packet.bytes)
    }
}

impl Packet {
    /// The packet of `status` and up to six bytes of `data` (the rest of a
    /// longer slice is not read).
    pub(crate) fn of_chunk(status: Form, data: &[U7]) -> Self {
        let chunk = &data[..data.len().min(6)];
        let mut bytes = [U7::default(); 6];
        bytes[..chunk.len()].copy_from_slice(chunk);
        Self {
            status,
            len: chunk.len() as u8,
            bytes,
        }
    }

    /// The packet of `status` and `data`.
    ///
    /// # Errors
    ///
    /// [`PacketError::TooLong`] for more than 6 bytes and
    /// [`PacketError::NotSevenBit`] for a byte of 128 or more.
    pub fn new(status: Form, data: &[u8]) -> Result<Self, PacketError> {
        if data.len() > 6 {
            return Err(PacketError::TooLong);
        }
        let mut bytes = [U7::default(); 6];
        for (slot, &b) in bytes.iter_mut().zip(data) {
            *slot = U7::new(b).ok_or(PacketError::NotSevenBit)?;
        }
        Ok(Self {
            status,
            len: data.len() as u8,
            bytes,
        })
    }

    /// The packet's role.
    #[must_use]
    pub const fn form(&self) -> Form {
        self.status
    }

    /// The valid data bytes, each below 128.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        bytemuck::cast_slice(self.bytes.split_at(self.len as usize).0)
    }

    /// The data bytes as a payload: of a `Complete` or `Start` packet, the head
    /// of the message's payload, which a reader of the message's first bytes
    /// (a Universal SysEx header, a MIDI-CI sub-ID) takes without a check, the
    /// packet holding only 7-bit values.
    ///
    /// ```
    /// use tutti_ump::sysex7::Form;
    /// use tutti_ump::sysex7::{Packet, Payload};
    ///
    /// let packet = Packet::new(Form::Complete, &[0x7E, 0x7F, 0x0D]).unwrap();
    /// assert_eq!(packet.payload(), Payload::of(&[0x7E, 0x7F, 0x0D]));
    /// ```
    #[must_use]
    pub fn payload(&self) -> Payload<'_> {
        Payload::of_packet(self)
    }
}

/// The index of the first byte of `bytes` with its top bit set, or `None` when
/// every byte is a 7-bit data byte.
#[must_use]
pub const fn first_non_seven_bit(bytes: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] & 0x80 != 0 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// A complete MIDI 1.0 System Exclusive message, checked once: it starts with
/// `0xF0`, ends with `0xF7`, and every byte between is 7-bit.
///
/// It borrows its bytes, framed as they appear on a MIDI 1.0 wire. A host that
/// sends one builds it at the edge, and the check is the type's, so no function
/// below it accepts a message with or without its delimiters. Bytes without
/// the delimiters are a [`Payload`].
///
/// # Examples
///
/// ```
///
/// use tutti_ump::sysex7::{Error, Message};
///
/// let message = Message::try_from(&[0xF0, 0x7E, 0x7F, 0xF7][..]).unwrap();
/// assert_eq!(message.payload().bytes(), [0x7E, 0x7F]);
/// assert_eq!(Message::try_from(&[0x7E, 0x7F][..]), Err(Error::MissingStart));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message<'a>(&'a [u8]);

/// The bytes between the `0xF0` and `0xF7` of a SysEx7 message, checked once:
/// every byte is 7-bit (M2-104 section 7.7).
///
/// It borrows its bytes, as [`Message`] does, so it has `try_from`, a const
/// [`of`](Self::of) for literals and [`bytes`](Self::bytes), and no `new` or
/// `get`: a derived range-checked type cannot cover a slice. A host that holds
/// unchecked bytes, a host's event for one, checks them here, and
/// [`Packets::from_payload`] then cannot refuse.
///
/// ```
///
/// use tutti_ump::sysex7::{Error, Payload};
///
/// assert_eq!(Payload::of(&[1, 2]).bytes(), [1, 2]);
/// assert_eq!(
///     Payload::try_from(&[1, 0x80][..]),
///     Err(Error::NotSevenBit { index: 1 })
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Payload<'a>(&'a [u8]);

impl AsRef<[u8]> for Payload<'_> {
    fn as_ref(&self) -> &[u8] {
        self.0
    }
}

impl AsRef<[u8]> for Message<'_> {
    fn as_ref(&self) -> &[u8] {
        self.0
    }
}

impl AsRef<[u8]> for Packet {
    fn as_ref(&self) -> &[u8] {
        self.bytes()
    }
}

impl<'a> Payload<'a> {
    /// The payload `bytes`, for a literal.
    ///
    /// # Panics
    ///
    /// When a byte is 128 or more.
    #[must_use]
    pub const fn of(bytes: &'a [u8]) -> Self {
        assert!(
            first_non_seven_bit(bytes).is_none(),
            "a SysEx7 payload byte is below 128"
        );
        Self(bytes)
    }

    /// The bytes of `packet`, which the packet holds as 7-bit values.
    pub(super) fn of_packet(packet: &'a Packet) -> Self {
        Self(packet.bytes())
    }

    /// The payload's bytes, none of them 128 or more.
    #[must_use]
    pub const fn bytes(self) -> &'a [u8] {
        self.0
    }
}

impl<'a> TryFrom<&'a [u8]> for Payload<'a> {
    type Error = Error;

    /// # Errors
    ///
    /// [`Error::NotSevenBit`] for the first byte that is 128 or more.
    fn try_from(bytes: &'a [u8]) -> Result<Self, Error> {
        match first_non_seven_bit(bytes) {
            Some(index) => Err(Error::NotSevenBit { index }),
            None => Ok(Self(bytes)),
        }
    }
}

impl<'a> From<Message<'a>> for Payload<'a> {
    fn from(message: Message<'a>) -> Self {
        message.payload()
    }
}

impl<'a> From<Payload<'a>> for &'a [u8] {
    fn from(payload: Payload<'a>) -> Self {
        payload.0
    }
}

/// Why bytes are not a System Exclusive message ([`Message`]) or a SysEx7
/// payload ([`Payload`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The first byte is not `0xF0` (or there are no bytes).
    #[error("a SysEx message starts with 0xF0")]
    MissingStart,
    /// The last byte is not `0xF7`, or the only byte is the `0xF0`.
    #[error("a SysEx message ends with 0xF7")]
    MissingEnd,
    /// A data byte is 128 or more. `index` counts from the first byte given:
    /// the `0xF0` of a framed message, the first payload byte of a payload.
    #[error("the byte at {index} is 128 or more, so it is not SysEx data")]
    NotSevenBit {
        /// The position of the first byte above `0x7F`.
        index: usize,
    },
}

impl<'a> Message<'a> {
    /// The whole message, delimiters included.
    #[must_use]
    pub const fn bytes(self) -> &'a [u8] {
        self.0
    }

    /// The message without its `0xF0` and `0xF7`: the payload SysEx7 carries.
    #[must_use]
    pub fn payload(self) -> Payload<'a> {
        // Checked in `try_from`: every byte between the delimiters is below 128.
        Payload(self.0.split_at(1).1.split_at(self.0.len() - 2).0)
    }

    /// The message as SysEx7 packets on `group` (M2-104 section 7.7): see
    /// [`Packets`]: [`Packets::from_payload`] of its payload.
    #[must_use]
    pub fn packets(self, group: MidiGroup) -> Packets<'a> {
        Packets::from_payload(group, self.payload())
    }
}

/// The SysEx7 packets (M2-104 section 7.7) of one payload: the bytes between
/// `0xF0` and `0xF7`, without them. Made by [`Message::packets`] for a
/// checked message, or by [`Packets::from_payload`] for a [`Payload`].
///
/// A payload of up to six bytes is one `Complete` packet (an empty one is a
/// `Complete` with no bytes). A longer one is a `Start`, any number of
/// `Continue`, then an `End`, each carrying six bytes except the last, which
/// carries one to six. Nothing is allocated, and the packets carry no timing:
/// the caller pairs each with an offset. [`Assembler`] is the inverse.
///
/// ```
/// use tutti_ump::{MidiGroup, Message};
/// use tutti_ump::sysex7::Form;
///
/// use tutti_ump::sysex7::{Packets, Payload};
///
/// let mut packets = Packets::from_payload(MidiGroup::new(0).unwrap(), Payload::of(&[1; 7]));
/// assert_eq!(packets.len(), 2);
/// let Ok(tutti_ump::Message::SysEx7(_, first)) = packets.next().unwrap().decode() else { unreachable!() };
/// assert_eq!(first.form(), Form::Start);
/// ```
#[derive(Clone, Debug)]
pub struct Packets<'a> {
    group: MidiGroup,
    /// The payload not yet packed.
    rest: Rest<'a>,
    /// Where the run lies in its message.
    part: SysEx7Part,
    /// Whether a packet has been yielded, so an empty payload is one packet.
    emitted: bool,
}

/// The payload of a [`Packets`] run, 7-bit by its owner's type.
#[derive(Clone, Copy, Debug)]
enum Rest<'a> {
    /// A [`Payload`]'s bytes.
    Bytes(&'a [u8]),
    /// A part's values, 7-bit by their type.
    Seven(&'a [U7]),
}

impl Rest<'_> {
    const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    const fn len(&self) -> usize {
        match self {
            Self::Bytes(b) => b.len(),
            Self::Seven(s) => s.len(),
        }
    }

    /// The first (up to) six values and what follows them.
    fn split(self) -> ([U7; 6], usize, Self) {
        let mut chunk = [U7::default(); 6];
        let n = self.len().min(6);
        match self {
            Self::Bytes(b) => {
                // Every byte is below 128 by the owner's check, so `masked` drops no bit.
                for (slot, &v) in chunk.iter_mut().zip(&b[..n]) {
                    *slot = U7::masked(v);
                }
                (chunk, n, Self::Bytes(&b[n..]))
            }
            Self::Seven(s) => {
                chunk[..n].copy_from_slice(&s[..n]);
                (chunk, n, Self::Seven(&s[n..]))
            }
        }
    }
}

/// Where a run of SysEx7 packets lies in its message (M2-104 section 7.7): the
/// whole of it, or one of the parts a divided message is sent in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SysEx7Part {
    /// The whole message.
    Only,
    /// The first part of a divided message.
    First,
    /// A part between the first and the last.
    Middle,
    /// The last part of a divided message.
    Last,
}

impl SysEx7Part {
    /// Whether the part's first packet is the message's first.
    const fn opens(self) -> bool {
        matches!(self, Self::Only | Self::First)
    }

    /// Whether the part's last packet is the message's last.
    const fn closes(self) -> bool {
        matches!(self, Self::Only | Self::Last)
    }
}

impl<'a> Packets<'a> {
    /// The packets of `payload`, a [`Message`]'s or a checked
    /// [`Payload`]. Nothing is masked and nothing is allocated.
    #[must_use]
    pub const fn from_payload(group: MidiGroup, payload: Payload<'a>) -> Self {
        Self {
            group,
            rest: Rest::Bytes(payload.0),
            part: SysEx7Part::Only,
            emitted: false,
        }
    }

    /// The packets of one `part` of a message, `data` being the part's bytes.
    ///
    /// The first packet of a [`First`](SysEx7Part::First) part is a `Start`
    /// (a `Complete` when the part is [`Only`](SysEx7Part::Only)), the last
    /// packet of a [`Last`](SysEx7Part::Last) part an `End`, and every other
    /// packet a `Continue`; each carries six bytes except a part's last, which
    /// carries the rest. A part with no bytes is one packet with none. The
    /// caller sends a divided message's parts in order, `First` through `Last`.
    #[must_use]
    pub fn part(group: MidiGroup, data: &'a [U7], part: SysEx7Part) -> Self {
        Self {
            group,
            rest: Rest::Seven(data),
            part,
            emitted: false,
        }
    }
}

impl Iterator for Packets<'_> {
    type Item = Ump;

    fn next(&mut self) -> Option<Ump> {
        if self.emitted && self.rest.is_empty() {
            return None;
        }
        let (chunk, n, rest) = self.rest.split();
        let status = Form::of_run(
            !self.part.opens() || self.emitted,
            !rest.is_empty() || !self.part.closes(),
        );
        self.rest = rest;
        self.emitted = true;
        let packet = Packet::of_chunk(status, &chunk[..n]);
        Some(Ump::from(crate::Message::SysEx7(self.group, packet)))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = match (self.emitted, self.rest.len()) {
            (true, 0) => 0,
            (_, len) => len.div_ceil(6).max(1),
        };
        (n, Some(n))
    }
}

impl ExactSizeIterator for Packets<'_> {}
impl FusedIterator for Packets<'_> {}

impl<'a> TryFrom<&'a [u8]> for Message<'a> {
    type Error = Error;

    /// # Errors
    ///
    /// [`Error::MissingStart`] unless the first byte is `0xF0`,
    /// [`Error::MissingEnd`] unless the last is `0xF7` (and it is not the
    /// same byte), and [`Error::NotSevenBit`] for the first byte between
    /// them that is 128 or more.
    fn try_from(bytes: &'a [u8]) -> Result<Self, Error> {
        let Some((&first, rest)) = bytes.split_first() else {
            return Err(Error::MissingStart);
        };
        if first != 0xF0 {
            return Err(Error::MissingStart);
        }
        let Some((&0xF7, interior)) = rest.split_last() else {
            return Err(Error::MissingEnd);
        };
        match first_non_seven_bit(interior) {
            Some(i) => Err(Error::NotSevenBit { index: i + 1 }),
            None => Ok(Self(bytes)),
        }
    }
}

impl<'a> From<Message<'a>> for &'a [u8] {
    fn from(message: Message<'a>) -> Self {
        message.0
    }
}

/// A multi-packet message in lane `lane`: its payload so far is
/// the first `len` bytes of the lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Open {
    lane: usize,
    len: usize,
}

/// Reassembles SysEx7 packets (M2-104 §7.7) into complete payloads (the bytes between
/// a message's `0xF0` and `0xF7`, which UMP SysEx7 does not carry), one stream per Group, inside a buffer the caller provides and
/// that is never grown.
///
/// A consumer that wants whole bytes (a host that hands a message on by one
/// pointer; MIDI-CI, which parses a message) feeds each
/// UMP of its stream to [`push`](Self::push), **not only the SysEx7 packets**,
/// and reads a completed message as the [`Payload`] it returns. The assembler
/// allocates nothing: it owns the buffer `B` (a `Vec<u8>` or boxed slice sized
/// by a caller that may allocate, an array) and uses its length as its room. Size it with
/// `Assembler::room_for`.
///
/// # The rule (M2-104 §7.7.1)
///
/// A System Exclusive stream belongs to its Group, so two Groups' messages
/// interleave freely. On a Group, any other message or UMP of that Group
/// (but a Continue or a System Real Time message) sent between a Start and its
/// End terminates the message, while Groupless messages (MT = 0x0 and 0xF) and
/// those of a different Group may be interspersed. So a message is
/// ended, dropped and counted, by the next UMP of its Group that is not a
/// Continue or a System Real Time message (status `0xF8` to `0xFF` of type
/// `0x1`): a channel voice message, a System Common message, a Flex Data
/// message, a Complete, a Start (which then opens a new message), a SysEx8 or
/// Mixed Data Set UMP. A Utility or UMP Stream message has no Group and ends
/// nothing; neither does a reserved type, which names no Group here.
///
/// # The message borrows the assembler
///
/// The [`Payload`] [`push`](Self::push) returns lies in the assembler's buffer and
/// borrows it until the next call: read it, or copy it, before pushing again.
///
/// # Policy
///
/// - **At most `lanes` messages are open at once**, one per Group. Each owns a
///   slot of `max_payload` bytes in the buffer; a `Start` on a Group while
///   every slot is held by other Groups is dropped whole and counted, and its
///   remaining packets are skipped silently. A host with one stream (a transport
///   with no Group, a MIDI 1.0 byte stream on its one Group) asks for one
///   lane; sixteen holds every Group's message at once, at sixteen messages of
///   room.
/// - **A message spans blocks.** A run left open at the end of a block (of
///   packets: a device callback, a block of a real-time caller) continues in the next, so a
///   dump longer than one block's packets arrives whole.
/// - **A gap upstream drops every open message, counted once each.** A queue between the
///   source and this assembler that overflows truncates its block's tail; its
///   owner calls [`reset`](Self::reset) after pushing the kept
///   packets, so the packets of the next block are never spliced onto a run
///   that lost some in between.
/// - **Over capacity, the whole message is dropped and counted**, never
///   truncated: its remaining packets are skipped, uncounted, up to its `End`. The
///   capacity is the `max_payload` given to [`new`](Self::new) and the
///   buffer's room.
/// - A `Continue` or `End` with no open message on its Group is a lost message
///   (see [the rules every assembler follows](crate#assemblers)).
///
/// Each lost message is counted once in [`dropped`](Self::dropped), when it
/// is lost. [`reset`](Self::reset) drops the open messages too.
///
/// # Memory
///
/// The buffer is `lanes` slots of `max_payload` bytes: a message completes in its slot,
/// which the Group's next message reuses only after the borrow ends. A one-packet message
/// is built in a small array of the assembler's own.
#[derive(Debug)]
pub struct Assembler<B> {
    /// The completed messages of this block in the buffer before the lanes,
    /// one run slot per Group.
    pool: LanePool<B, Slot<Open>>,
    /// A one-packet message's payload: up to six bytes.
    single: [u8; 6],
}

/// Where a completed message lies.
#[derive(Clone, Copy)]
enum Done {
    /// In the buffer, from `start`.
    Lane { start: usize, len: usize },
    /// In the assembler's own array.
    Single { len: usize },
}

impl Assembler<()> {
    /// The buffer length that holds `lanes` open messages of `max_payload`
    /// bytes.
    ///
    /// It is on `Assembler<()>` so that a caller sizing a buffer names no
    /// buffer type: `Assembler::room_for(max, lanes)`.
    #[must_use]
    pub const fn room_for(max_payload: usize, lanes: usize) -> usize {
        max_payload * lanes
    }
}

impl Assembler<Box<[u8]>> {
    /// An assembler over a boxed buffer of [`room_for`](Assembler::room_for)
    /// bytes, for payloads of up to `max_payload` bytes, with up to `lanes` open at once. It
    /// allocates the buffer once, so a real-time caller builds it before it starts.
    ///
    /// # Errors
    ///
    /// [`LaneCountError::TooMany`] for more than sixteen lanes (checked before
    /// the buffer is allocated).
    pub fn boxed(max_payload: usize, lanes: usize) -> Result<Self, LaneCountError> {
        let room = Assembler::room_for(max_payload, lanes);
        Self::new(alloc::vec![0; room].into_boxed_slice(), max_payload, lanes)
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>> Assembler<B> {
    /// An assembler over `buf` for messages whose payload is up to `max_payload` bytes,
    /// with up to `lanes` of them open at once (at most
    /// sixteen, one per Group). Its room is `buf`'s length: `lanes` slots of
    /// `max_payload` bytes. With no lanes it drops (and counts) every message.
    ///
    /// # Errors
    ///
    /// [`LaneCountError`] for more than sixteen lanes, or a buffer shorter than
    /// `lanes * max_payload`.
    pub fn new(buf: B, max_payload: usize, lanes: usize) -> Result<Self, LaneCountError> {
        Ok(Self {
            pool: LanePool::new(buf, max_payload, lanes, |s: &Slot<Open>| s.lost(|_| ()))?,
            single: [0; 6],
        })
    }

    /// The longest payload this assembler hands on, in bytes.
    #[must_use]
    pub fn max_payload(&self) -> usize {
        self.pool.lane_len()
    }

    /// Take in one UMP of the stream, whatever it is. Never allocates.
    ///
    /// A SysEx7 packet extends or completes its Group's message. Any other UMP
    /// is [`Step::Unrelated`], for the caller to convert as usual, and ends
    /// its Group's open message unless it is a System Real Time message (see
    /// the type's rule). A malformed SysEx7 packet (a length past six, a data
    /// byte of 128 or more) is [`Step::Held`] and has no effect.
    ///
    /// # Panics
    ///
    /// Never: a payload it completes is 7-bit bytes.
    pub fn push(&mut self, ump: Ump) -> Step<Payload<'_>> {
        let bytes = match self.take(ump) {
            Step::Unrelated => return Step::Unrelated,
            Step::Held => return Step::Held,
            Step::Complete(Done::Lane { start, len }) => &self.pool.buf()[start..start + len],
            Step::Complete(Done::Single { len }) => &self.single[..len],
        };
        Step::Complete(Payload::try_from(bytes).expect("a completed payload is 7-bit bytes"))
    }

    /// Takes in `ump`: where the message it completes lies, if it does.
    fn take(&mut self, ump: Ump) -> Step<Done> {
        let (group, packet) = match ump.decode() {
            Ok(crate::Message::SysEx7(group, packet)) => (group, packet),
            Ok(_) => return self.other(ump),
            Err(_) if ump.message_type() == MessageType::SysEx7 => return Step::Held,
            Err(_) => return self.other(ump),
        };
        let payload = packet.bytes();
        let g = group.index();
        match packet.form() {
            Form::Complete => {
                self.pool.lose(g);
                self.single(payload)
            }
            Form::Start => {
                self.pool.supersede(g);
                self.start(g, payload);
                Step::Held
            }
            Form::Continue => {
                match self.pool.slot(g) {
                    Some(Slot::Assembling(Open { lane, len })) => {
                        self.extend(g, lane, len, payload);
                    }
                    Some(Slot::Discarding(())) => {}
                    // No message open: counted, and its rest skipped up to its End.
                    None => self.pool.drop_whole(g, ()),
                }
                Step::Held
            }
            Form::End => match self.pool.slot(g) {
                Some(Slot::Assembling(Open { lane, len })) => self.finish(g, lane, len, payload),
                Some(Slot::Discarding(())) => {
                    self.pool.clear(g);
                    Step::Held
                }
                None => {
                    self.pool.count_drop();
                    Step::Held
                }
            },
        }
    }

    /// The stream has a gap, or its consumer was reset: drop every open message, counted
    /// (like any message that never reaches the consumer), so packets that follow are never
    /// spliced onto one. An upstream queue that overflowed calls it after pushing the packets
    /// it kept. Never allocates.
    pub fn reset(&mut self) {
        self.pool.reset();
    }

    /// Messages lost since this assembler was made (a [`reset`](Self::reset)
    /// does not zero it), each counted once, when it is lost, however it broke
    /// (see [the rules every assembler follows](crate#assemblers)): longer than
    /// [`max_payload`](Self::max_payload), interrupted by a later UMP of their
    /// Group, found no free lane, open at a [`reset`](Self::reset), missing its `Start`, or found the buffer's room for completed
    /// messages full (more packets in one block than it was sized for).
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.pool.dropped()
    }

    /// A UMP that is not a well-formed SysEx7 packet.
    fn other(&mut self, ump: Ump) -> Step<Done> {
        self.pool.interrupt(ump);
        Step::Unrelated
    }

    /// Open a message on Group `g`: `payload`, in a free lane.
    fn start(&mut self, g: usize, payload: &[u8]) {
        let free = self.pool.free_lane(|run| match run {
            Slot::Assembling(open) => Some(open.lane),
            Slot::Discarding(()) => None,
        });
        let Some(lane) = free else {
            self.pool.drop_whole(g, ());
            return;
        };
        self.extend(g, lane, 0, payload);
    }

    /// Append `payload` to Group `g`'s message of `len` bytes in `lane`, or,
    /// past the message's capacity, drop it whole and skip
    /// the rest of it.
    fn extend(&mut self, g: usize, lane: usize, len: usize, payload: &[u8]) {
        let new_len = len + payload.len();
        if new_len > self.max_payload() {
            self.pool.drop_whole(g, ());
            return;
        }
        let at = self.pool.lane_start(lane) + len;
        self.pool.buf_mut()[at..at + payload.len()].copy_from_slice(payload);
        self.pool
            .set(g, Slot::Assembling(Open { lane, len: new_len }));
    }

    /// Close Group `g`'s message with `payload`, and move it into
    /// the completed messages.
    fn finish(&mut self, g: usize, lane: usize, len: usize, payload: &[u8]) -> Step<Done> {
        self.extend(g, lane, len, payload);
        let Some(Slot::Assembling(Open { len, .. })) = self.pool.slot(g) else {
            // Over capacity: `extend` dropped it and counted.
            self.pool.clear(g);
            return Step::Held;
        };
        self.pool.clear(g);
        let start = self.pool.lane_start(lane);
        Step::Complete(Done::Lane { start, len })
    }

    /// Complete a one-packet message.
    fn single(&mut self, payload: &[u8]) -> Step<Done> {
        // With no lane there is no stream to carry a message: it is dropped, as a multi-packet one is.
        if payload.len() > self.max_payload() || self.pool.lanes() == 0 {
            self.pool.count_drop();
            return Step::Held;
        }
        self.single[..payload.len()].copy_from_slice(payload);
        Step::Complete(Done::Single { len: payload.len() })
    }
}
