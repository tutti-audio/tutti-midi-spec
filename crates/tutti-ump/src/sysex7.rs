//! System Exclusive (SysEx) messages in 7-bit form (M2-104 section 7.7): [`Message`] and
//! [`Payload`] hold a checked MIDI 1.0 SysEx message; [`Packets`] cuts one into UMP
//! packets; [`Assembler`] joins packets back.

use core::iter::FusedIterator;

use alloc::boxed::Box;

use crate::assembler::{CapacityError, RegionPool, Slot, Step};

use crate::{Form, Group, MessageType, Ump};
use tutti_midi1::U7;
use tutti_midi1::data_format::first_non_seven_bit;
use tutti_units::Losses;

/// One System Exclusive (7-bit) packet: up to 6 data bytes.
///
/// M2-104 section 7.7 and Table 18 (System Exclusive (7-Bit) Messages).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "(Form, u8, [U7; 6])", into = "(Form, u8, [U7; 6])")
)]
pub struct Packet {
    status: Form,
    len: u8,
    bytes: [U7; Self::CAPACITY],
}

/// Why the data is not a [`Packet`].
///
/// M2-104 section 7.7 (the `# of bytes` field is 0 to 6).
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

/// The error returned when deserializing a SysEx7 or SysEx8 packet whose fields are
/// inconsistent.
///
/// M2-104 sections 7.7 and 7.8 (the `# of bytes` field; unused bytes shall be zero).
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
        if usize::from(len) > Self::CAPACITY {
            return Err(FieldsError::TooLong {
                max: Self::CAPACITY as u8,
            });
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
    /// The most data bytes a packet carries (M2-104 section 7.7).
    pub const CAPACITY: usize = 6;

    /// The packet of `status` and `data`, at most six bytes that are already seven-bit.
    ///
    /// # Panics
    ///
    /// If `data` holds more than six bytes: every caller cuts its chunks to six.
    pub(crate) fn from_chunk(status: Form, data: &[U7]) -> Self {
        assert!(
            data.len() <= Self::CAPACITY,
            "a SysEx7 packet carries at most six bytes"
        );
        let mut bytes = [U7::MIN; Self::CAPACITY];
        bytes[..data.len()].copy_from_slice(data);
        Self {
            status,
            len: data.len() as u8,
            bytes,
        }
    }
}

impl Packet {
    /// The packet of `status` and `data`.
    ///
    /// # Errors
    ///
    /// [`PacketError::TooLong`] for more than 6 bytes and
    /// [`PacketError::NotSevenBit`] for a byte of 128 or more.
    pub fn new(status: Form, data: &[u8]) -> Result<Self, PacketError> {
        if data.len() > Self::CAPACITY {
            return Err(PacketError::TooLong);
        }
        let mut bytes = [U7::MIN; Self::CAPACITY];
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

    /// Returns the packet's data bytes as a [`Payload`]. For a `Complete` or `Start`
    /// packet these are the first bytes of the message, such as the manufacturer id or a
    /// Universal SysEx header.
    ///
    /// ```
    /// use tutti_ump::Form;
    /// use tutti_ump::sysex7::{Packet, Payload};
    ///
    /// let packet = Packet::new(Form::Complete, &[0x7E, 0x7F, 0x0D]).unwrap();
    /// assert_eq!(packet.payload(), Payload::try_from(&[0x7E, 0x7F, 0x0D][..]).unwrap());
    /// ```
    #[must_use]
    pub fn payload(&self) -> Payload<'_> {
        Payload(self.bytes())
    }
}

/// A MIDI 1.0 System Exclusive message: bytes that start with `0xF0`, end with `0xF7`,
/// and contain only 7-bit bytes in between.
///
/// M2-104 section 7.7 (System Exclusive (7-Bit) Messages).
///
/// It borrows the bytes, framed as they appear on a MIDI 1.0 wire. Create one with
/// `Message::try_from(bytes)`, which checks them. To use the bytes without the `0xF0`
/// and `0xF7`, see [`Payload`].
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

/// The bytes of a SysEx message between its `0xF0` and `0xF7`, each checked to be 7-bit
/// (M2-104 section 7.7).
///
/// It borrows the bytes. Use `Payload::try_from(bytes)` to check a slice;
/// [`Packets::from_payload`] takes one.
///
/// ```
///
/// use tutti_ump::sysex7::{Error, Payload};
///
/// assert_eq!(Payload::try_from(&[1, 2][..]).unwrap().bytes(), [1, 2]);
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
    /// The payload's bytes, none of them 128 or more.
    #[must_use]
    pub const fn bytes(self) -> &'a [u8] {
        self.0
    }

    /// The payload's bytes as the data bytes they are.
    pub fn data(self) -> impl ExactSizeIterator<Item = U7> + 'a {
        // Checked when the payload was made, so the mask changes none.
        self.0.iter().copied().map(U7::masked)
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

impl<'a> From<&'a [U7]> for Payload<'a> {
    /// Data bytes are a payload as they are.
    fn from(data: &'a [U7]) -> Self {
        Self(bytemuck::cast_slice(data))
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
///
/// M2-104 section 7.7 (System Exclusive (7-Bit) Messages).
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
    pub fn packets(self, group: Group) -> Packets<'a> {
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
/// use tutti_ump::{Group, Message};
/// use tutti_ump::Form;
///
/// use tutti_ump::sysex7::{Packets, Payload};
///
/// let mut packets = Packets::from_payload(Group::new(0).unwrap(), Payload::try_from(&[1; 7][..]).unwrap());
/// assert_eq!(packets.len(), 2);
/// let Ok(tutti_ump::Message::SysEx7(_, first)) = packets.next().unwrap().decode() else { unreachable!() };
/// assert_eq!(first.form(), Form::Start);
/// ```
#[derive(Clone, Debug)]
pub struct Packets<'a> {
    group: Group,
    /// The payload not yet packed.
    rest: Rest<'a>,
    /// Where the sequence lies in its message.
    part: Form,
    /// Whether a packet has been yielded, so an empty payload is one packet.
    emitted: bool,
}

/// The payload of a [`Packets`] sequence, 7-bit by its owner's type.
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
    fn split(self) -> ([U7; Packet::CAPACITY], usize, Self) {
        let mut chunk = [U7::MIN; Packet::CAPACITY];
        let n = self.len().min(Packet::CAPACITY);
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

impl<'a> Packets<'a> {
    /// The packets of `payload`, a [`Message`]'s or a checked
    /// [`Payload`]. Nothing is masked and nothing is allocated.
    #[must_use]
    pub const fn from_payload(group: Group, payload: Payload<'a>) -> Self {
        Self {
            group,
            rest: Rest::Bytes(payload.0),
            part: Form::Complete,
            emitted: false,
        }
    }

    /// Returns the packets for one `part` of a message you are sending in pieces, `data`
    /// being the part's bytes: [`Complete`](Form::Complete) for the whole message,
    /// [`Start`](Form::Start) for its first part, [`Continue`](Form::Continue) for a part
    /// between the first and the last and [`End`](Form::End) for its last. Send the parts in
    /// order, `Start` through `End`.
    ///
    /// The first packet of a `Start` part is a `Start` (a `Complete` when the part is
    /// `Complete`), the last packet of an `End` part an `End`, and every other packet a
    /// `Continue`; each carries six bytes except a part's last, which carries the rest. A
    /// part with no bytes is one packet with none.
    #[must_use]
    pub fn from_part(group: Group, data: &'a [U7], part: Form) -> Self {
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
        let status = Form::new(
            !self.part.opens() || self.emitted,
            !rest.is_empty() || !self.part.closes(),
        );
        self.rest = rest;
        self.emitted = true;
        let packet = Packet::from_chunk(status, &chunk[..n]);
        Some(Ump::from(crate::Message::SysEx7(self.group, packet)))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = match (self.emitted, self.rest.len()) {
            (true, 0) => 0,
            (_, len) => len.div_ceil(Packet::CAPACITY).max(1),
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

/// A multi-packet message in region `region`: its payload so far is
/// the first `len` bytes of the region.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Open {
    region: usize,
    len: usize,
    /// The packets taken of it.
    packets: usize,
}

/// Joins SysEx7 packets into complete messages (M2-104 section 7.7).
///
/// Feed every packet of a stream to [`push`](Self::push), not only the SysEx7 ones: a
/// packet of another kind in the middle of a SysEx message ends that message.
/// [`push`](Self::push) returns a [`Step`]; when a message completes you get its
/// [`Payload`] (the bytes between the `0xF0` and `0xF7`, which UMP SysEx7 does not
/// carry), which borrows the assembler until the next call: read it, or copy it, before
/// pushing again. The assembler uses a buffer `B` you provide (a `Vec<u8>`, a boxed slice
/// or an array) and never allocates or grows it; [`Assembler::buffer_len`] says how large to
/// make it. It keeps one open message for each Group, so two Groups' messages can
/// interleave.
///
/// # Interruption (M2-104 section 7.7.1)
///
/// A System Exclusive stream belongs to its Group. On a Group, any other message or UMP of
/// that Group (but a Continue or a System Real Time message) sent between a Start and its
/// End terminates the message, while Groupless messages (message types 0x0 and 0xF) and
/// those of a different Group may be interspersed. So a message is ended, discarded and
/// counted, by the next UMP of its Group that is not a Continue or a System Real Time
/// message (status `0xF8` to `0xFF` of type `0x1`): a channel voice message, a System
/// Common message, a Flex Data message, a Complete, a Start (which then opens a new
/// message), a SysEx8 or Mixed Data Set UMP. A Utility or UMP Stream message has no Group
/// and ends nothing; neither does a reserved type, which names no Group here.
///
/// # Behaviour
///
/// - **At most `simultaneous` messages are open at once**, one per Group. Each owns a slot of
///   `max_payload` bytes in the buffer; a `Start` on a Group while every slot is kept by
///   other Groups is discarded whole and counted, and its remaining packets are skipped
///   silently. A host with one stream (a transport with no Group, a MIDI 1.0 byte stream
///   on its one Group) asks for one region; sixteen holds every Group's message at once, at
///   sixteen messages of room.
/// - **A message spans blocks.** A message left open at the end of a block of packets (a
///   device callback, say) continues in the next, so a dump longer than one block arrives
///   whole.
/// - **A gap upstream discards every open message, counted once each.** A queue between
///   the source and this assembler that overflows truncates its block's tail; its owner
///   calls [`reset`](Self::reset) after pushing the kept packets, so the packets of the
///   next block are never spliced onto a message that lost some in between.
/// - **A message longer than the capacity is discarded whole and counted**, never
///   truncated: its remaining packets are skipped, uncounted, up to its `End`. The
///   capacity is the `max_payload` given to [`new`](Self::new) and the buffer's room.
/// - A `Continue` or `End` with no open message on its Group is a lost message
///   (see [the rules every assembler follows](crate#assemblers)).
///
/// Each lost message is counted once in [`dropped`](Self::dropped), when it is lost.
/// [`reset`](Self::reset) discards the open messages too.
///
/// # Buffer size
///
/// The buffer is `simultaneous` slots of `max_payload` bytes: a message completes in its slot,
/// which the Group's next message reuses only after the borrow ends. A one-packet message
/// is built in a small array of the assembler's own.
///
/// # Examples
///
/// ```
/// use tutti_ump::sysex7::{Assembler, Message};
/// use tutti_ump::Group;
/// use tutti_ump::assembler::Step;
///
/// let wire = [0xF0, 1, 2, 3, 4, 5, 6, 7, 8, 0xF7];
/// let message = Message::try_from(&wire[..]).unwrap();
/// let mut assembler = Assembler::boxed(16, 1).unwrap();
/// let mut seen = None;
/// for packet in message.packets(Group::MIN) {
///     if let Step::Complete(payload) = assembler.push(packet) {
///         seen = Some(payload.bytes().to_vec());
///     }
/// }
/// assert_eq!(seen.unwrap(), [1, 2, 3, 4, 5, 6, 7, 8]);
/// ```
#[derive(Debug)]
pub struct Assembler<B> {
    /// The completed messages of this block in the buffer before the regions,
    /// one sequence slot per Group.
    pool: RegionPool<B, Slot<Open>>,
    /// A one-packet message's payload.
    single: [u8; Packet::CAPACITY],
}

/// Where a completed message lies.
#[derive(Clone, Copy)]
enum Done {
    /// In the buffer, from `start`.
    Region { start: usize, len: usize },
    /// In the assembler's own array.
    Single { len: usize },
}

impl Assembler<()> {
    /// Returns the buffer size, in bytes, needed to hold `simultaneous` open messages of up to
    /// `max_payload` bytes. Call it as `Assembler::buffer_len(max_payload, simultaneous)`.
    #[must_use]
    pub const fn buffer_len(max_payload: usize, simultaneous: usize) -> usize {
        max_payload * simultaneous
    }
}

impl Assembler<Box<[u8]>> {
    /// Creates an assembler over a boxed buffer of [`buffer_len`](Assembler::buffer_len)
    /// bytes, for payloads of up to `max_payload` bytes, with up to `simultaneous` open at once.
    /// Allocates the buffer once; create it before you start processing.
    ///
    /// # Errors
    ///
    /// [`CapacityError::TooMany`] for more than sixteen regions (checked before
    /// the buffer is allocated).
    pub fn boxed(max_payload: usize, simultaneous: usize) -> Result<Self, CapacityError> {
        let room = Assembler::buffer_len(max_payload, simultaneous);
        Self::new(
            alloc::vec![0; room].into_boxed_slice(),
            max_payload,
            simultaneous,
        )
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>> Assembler<B> {
    /// Creates an assembler over `buffer` for messages whose payload is up to `max_payload`
    /// bytes, with up to `simultaneous` of them open at once (at most sixteen, one per Group). Its room is `buffer`'s length: `simultaneous` slots of
    /// `max_payload` bytes. With no regions it drops (and counts) every message.
    ///
    /// # Errors
    ///
    /// [`CapacityError`] for more than sixteen regions, or a buffer shorter than
    /// `simultaneous * max_payload`.
    pub fn new(buffer: B, max_payload: usize, simultaneous: usize) -> Result<Self, CapacityError> {
        Ok(Self {
            pool: RegionPool::new(buffer, max_payload, simultaneous, |s: &Slot<Open>| {
                s.lost(|_| ())
            })?,
            single: [0; Packet::CAPACITY],
        })
    }

    /// Creates an assembler of one open message over all of `buffer`, whose length is the longest
    /// payload it hands on: for a source of one Group, such as a MIDI 1.0 byte stream. It cannot
    /// fail, since one message always has the room it asks for.
    ///
    /// ```
    /// let assembler = tutti_ump::sysex7::Assembler::with_single_message([0; 128]);
    /// assert_eq!(assembler.max_payload(), 128);
    /// ```
    pub fn with_single_message(buffer: B) -> Self {
        Self {
            pool: RegionPool::with_one_region(buffer, |s: &Slot<Open>| s.lost(|_| ())),
            single: [0; Packet::CAPACITY],
        }
    }

    /// The longest payload this assembler hands on, in bytes.
    #[must_use]
    pub fn max_payload(&self) -> usize {
        self.pool.region_len()
    }

    /// Takes in one UMP of the stream, whatever it is. Never allocates.
    ///
    /// A SysEx7 packet extends or completes its Group's message. Any other UMP
    /// is [`Step::Ignored`], for the caller to convert as usual, and ends
    /// its Group's open message unless it is a System Real Time message (see
    /// the type's rule). A malformed SysEx7 packet (a length past six, a data
    /// byte of 128 or more) is [`Step::Consumed`] and has no effect.
    #[expect(
        clippy::missing_panics_doc,
        reason = "the expect cannot fail: a completed payload holds only 7-bit bytes"
    )]
    pub fn push(&mut self, ump: Ump) -> Step<Payload<'_>> {
        let bytes = match self.take(ump) {
            Step::Ignored => return Step::Ignored,
            Step::Consumed => return Step::Consumed,
            Step::Complete(Done::Region { start, len }) => &self.pool.buffer()[start..start + len],
            Step::Complete(Done::Single { len }) => &self.single[..len],
        };
        Step::Complete(Payload::try_from(bytes).expect("a completed payload is 7-bit bytes"))
    }

    /// Takes in `ump`: where the message it completes lies, if it does.
    fn take(&mut self, ump: Ump) -> Step<Done> {
        let (group, packet) = match ump.decode() {
            Ok(crate::Message::SysEx7(group, packet)) => (group, packet),
            Ok(_) => return self.other(ump),
            Err(_) if ump.message_type() == MessageType::SysEx7 => return Step::Consumed,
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
                Step::Consumed
            }
            Form::Continue => {
                match self.pool.slot(g) {
                    Some(Slot::Assembling(open)) => {
                        self.extend(g, open, payload);
                    }
                    Some(Slot::Discarding(())) => {}
                    // No message open: counted, and its rest skipped up to its End.
                    None => self.pool.drop_whole(g, ()),
                }
                Step::Consumed
            }
            Form::End => match self.pool.slot(g) {
                Some(Slot::Assembling(open)) => self.finish(g, open, payload),
                Some(Slot::Discarding(())) => {
                    self.pool.clear(g);
                    Step::Consumed
                }
                None => {
                    self.pool.count_drop();
                    Step::Consumed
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
    /// Group, found no free region, open at a [`reset`](Self::reset), missing its `Start`, or found the buffer's room for completed
    /// messages full (more packets in one block than it was sized for).
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.pool.dropped()
    }

    /// The packets taken of messages still open, which are neither handed on nor counted in
    /// [`dropped`](Self::dropped) yet: what a sender that ends here has taken and not sent.
    ///
    /// ```
    /// use tutti_ump::sysex7::{Assembler, Payload, Packets};
    /// use tutti_ump::Group;
    ///
    /// let mut assembler = Assembler::with_single_message([0; 16]);
    /// let data = [1; 14];
    /// let packets = Packets::from_payload(Group::MIN, Payload::try_from(&data[..]).unwrap());
    /// let open: Vec<usize> = packets
    ///     .map(|packet| {
    ///         assembler.push(packet);
    ///         assembler.open_packets()
    ///     })
    ///     .collect();
    /// assert_eq!(open, [1, 2, 0]);
    /// ```
    #[must_use]
    pub fn open_packets(&self) -> usize {
        self.pool
            .entries()
            .map(|entry| match entry {
                Slot::Assembling(open) => open.packets,
                Slot::Discarding(()) => 0,
            })
            .sum()
    }

    /// A UMP that is not a well-formed SysEx7 packet.
    fn other(&mut self, ump: Ump) -> Step<Done> {
        self.pool.interrupt(ump);
        Step::Ignored
    }

    /// Open a message on Group `g`: `payload`, in a free region.
    fn start(&mut self, g: usize, payload: &[u8]) {
        let free = self.pool.free_region(|entry| match entry {
            Slot::Assembling(open) => Some(open.region),
            Slot::Discarding(()) => None,
        });
        let Some(region) = free else {
            self.pool.drop_whole(g, ());
            return;
        };
        let empty = Open {
            region,
            len: 0,
            packets: 0,
        };
        self.extend(g, empty, payload);
    }

    /// Append the packet's `payload` to Group `g`'s message `open`, or, past the message's capacity, drop it whole and skip
    /// the rest of it.
    fn extend(&mut self, g: usize, open: Open, payload: &[u8]) {
        let new_len = open.len + payload.len();
        if new_len > self.max_payload() {
            self.pool.drop_whole(g, ());
            return;
        }
        let at = self.pool.region_start(open.region) + open.len;
        self.pool.buffer_mut()[at..at + payload.len()].copy_from_slice(payload);
        self.pool.set(
            g,
            Slot::Assembling(Open {
                region: open.region,
                len: new_len,
                packets: open.packets + 1,
            }),
        );
    }

    /// Close Group `g`'s message with `payload`, and move it into
    /// the completed messages.
    fn finish(&mut self, g: usize, open: Open, payload: &[u8]) -> Step<Done> {
        self.extend(g, open, payload);
        let Some(Slot::Assembling(Open { region, len, .. })) = self.pool.slot(g) else {
            // Over capacity: `extend` dropped it and counted.
            self.pool.clear(g);
            return Step::Consumed;
        };
        self.pool.clear(g);
        let start = self.pool.region_start(region);
        Step::Complete(Done::Region { start, len })
    }

    /// Complete a one-packet message.
    fn single(&mut self, payload: &[u8]) -> Step<Done> {
        // With no region there is no stream to carry a message: it is dropped, as a multi-packet one is.
        if payload.len() > self.max_payload() || self.pool.simultaneous() == 0 {
            self.pool.count_drop();
            return Step::Consumed;
        }
        self.single[..payload.len()].copy_from_slice(payload);
        Step::Complete(Done::Single { len: payload.len() })
    }
}
