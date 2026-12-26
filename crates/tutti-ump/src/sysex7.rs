//! System Exclusive (SysEx) messages: a manufacturer's own data, cut into packets of 7-bit bytes.
//!
//! A key press fits in one short message. A synthesizer's settings or a firmware update do not.
//! MIDI sends them as *System Exclusive*: the byte `0xF0`, any number of bytes below 128, then
//! `0xF7`. MIDI 2.0 carries the bytes between those two in *packets* of up to six (M2-104
//! section 7.7).
//!
//! # Examples
//!
//! Cutting a message into packets and joining them again:
//!
//! ```
//! use tutti_ump::Group;
//! use tutti_ump::assembler::Step;
//! use tutti_ump::sysex7::{Assembler, Message};
//!
//! // Eight data bytes between the start and end markers: two packets.
//! let wire = [0xF0, 1, 2, 3, 4, 5, 6, 7, 8, 0xF7];
//! let message = Message::try_from(&wire[..]).unwrap();
//! let mut assembler = Assembler::boxed(16, 1).unwrap();
//! let mut done = 0;
//! for packet in message.packets(Group::MIN) {
//!     if let Step::Complete(payload) = assembler.push(packet) {
//!         assert_eq!(payload, message.payload());
//!         done += 1;
//!     }
//! }
//! assert_eq!(done, 1);
//! ```
//!
//! [`Message`] checks a whole message, [`Packets`] cuts it up and [`Assembler`] joins the
//! packets that arrive.

use core::iter::FusedIterator;

use alloc::boxed::Box;

use crate::assembler::{CapacityError, RegionPool, Slot, Step, check_count};

use crate::{Form, Group, MessageType, Ump};
use tutti_midi1::U7;
use tutti_midi1::data_format::first_non_seven_bit;
use tutti_units::Losses;

/// One SysEx packet: up to six data bytes and its place in the message.
///
/// The place is a [`Form`]: the whole message, its start, a middle part or its end. You meet a
/// packet when you decode a [`Ump`]; to send a message, use [`Packets`].
///
/// M2-104 section 7.7 and Table 18 (System Exclusive (7-Bit) Messages).
///
/// # Examples
///
/// ```
/// use tutti_ump::Form;
/// use tutti_ump::sysex7::{Packet, PacketError};
///
/// let packet = Packet::new(Form::Complete, &[0x7E, 0x7F]).unwrap();
/// assert_eq!((packet.form(), packet.bytes()), (Form::Complete, &[0x7E, 0x7F][..]));
/// // A seventh byte does not fit, and neither does a byte of 128.
/// assert_eq!(Packet::new(Form::Start, &[0; 7]), Err(PacketError::TooLong));
/// assert_eq!(Packet::new(Form::Start, &[128]), Err(PacketError::NotSevenBit));
/// ```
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

/// Why some bytes do not make a [`Packet`].
///
/// There are more than six, or one of them is 128 or more.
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

/// Why a deserialized SysEx7 or SysEx8 packet is refused.
///
/// Its length is more than a packet holds, or a byte after that length is not zero.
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
    /// Creates a packet at place `status` in its message, holding `data`.
    ///
    /// # Errors
    ///
    /// Returns [`PacketError::TooLong`] if `data` holds more than 6 bytes, and
    /// [`PacketError::NotSevenBit`] if a byte is 128 or more.
    ///
    /// # Examples
    ///
    /// See the example on [`Packet`].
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

    /// Returns the packet's place in its message.
    #[must_use]
    pub const fn form(&self) -> Form {
        self.status
    }

    /// Returns the data bytes, each below 128.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        bytemuck::cast_slice(self.bytes.split_at(self.len as usize).0)
    }

    /// Returns the data bytes as a [`Payload`].
    ///
    /// For a `Complete` or `Start` packet these are the first bytes of the message. They usually
    /// say who the message is for: a manufacturer id or a Universal SysEx header.
    ///
    /// # Examples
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

/// A whole SysEx message: `0xF0`, bytes below 128, then `0xF7`.
///
/// This is the form a MIDI 1.0 cable carries. The message borrows your bytes and checks them,
/// so create it with `Message::try_from`. For the bytes without the two markers, see
/// [`Payload`].
///
/// M2-104 section 7.7 (System Exclusive (7-Bit) Messages).
///
/// # Examples
///
/// ```
/// use tutti_ump::sysex7::{Error, Message};
///
/// let message = Message::try_from(&[0xF0, 0x7E, 0x7F, 0xF7][..]).unwrap();
/// assert_eq!(message.payload().bytes(), [0x7E, 0x7F]);
/// assert_eq!(Message::try_from(&[0x7E, 0x7F][..]), Err(Error::MissingStart));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message<'a>(&'a [u8]);

/// The data of a SysEx message: the bytes between `0xF0` and `0xF7`, each below 128.
///
/// This is what the packets carry. It borrows your bytes; [`Packets::from_payload`] takes one.
///
/// M2-104 section 7.7.
///
/// # Examples
///
/// ```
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
    /// Returns the bytes.
    ///
    /// See the example on [`Payload`].
    #[must_use]
    pub const fn bytes(self) -> &'a [u8] {
        self.0
    }

    /// Returns the bytes as [`U7`] values, the type of a number from 0 to 127.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex7::Payload;
    ///
    /// let payload = Payload::try_from(&[1, 127][..]).unwrap();
    /// let values: Vec<u8> = payload.data().map(|v| v.get()).collect();
    /// assert_eq!(values, [1, 127]);
    /// ```
    pub fn data(self) -> impl ExactSizeIterator<Item = U7> + 'a {
        // Checked when the payload was made, so the mask changes none.
        self.0.iter().copied().map(U7::masked)
    }
}

impl<'a> TryFrom<&'a [u8]> for Payload<'a> {
    type Error = Error;

    /// # Errors
    ///
    /// Returns [`Error::NotSevenBit`] for the first byte that is 128 or more.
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

/// Why some bytes are not a SysEx [`Message`] or [`Payload`].
///
/// A start or end marker is missing, or a data byte is 128 or more.
///
/// M2-104 section 7.7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The first byte is not `0xF0`, or there are no bytes.
    #[error("a SysEx message starts with 0xF0")]
    MissingStart,
    /// The last byte is not `0xF7`, or the only byte is the `0xF0`.
    #[error("a SysEx message ends with 0xF7")]
    MissingEnd,
    /// A data byte is 128 or more.
    ///
    /// `index` counts from the first byte given: the `0xF0` of a whole message, or the first byte
    /// of a payload.
    #[error("the byte at {index} is 128 or more, so it is not SysEx data")]
    NotSevenBit {
        /// The position of the first byte above `0x7F`.
        index: usize,
    },
}

impl<'a> Message<'a> {
    /// Returns the whole message, `0xF0` and `0xF7` included.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex7::Message;
    ///
    /// let message = Message::try_from(&[0xF0, 0x41, 0xF7][..]).unwrap();
    /// assert_eq!(message.bytes(), [0xF0, 0x41, 0xF7]);
    /// assert_eq!(message.payload().bytes(), [0x41]);
    /// ```
    #[must_use]
    pub const fn bytes(self) -> &'a [u8] {
        self.0
    }

    /// Returns the message without its `0xF0` and `0xF7`.
    ///
    /// The example on [`bytes`](Self::bytes) shows the two side by side.
    #[must_use]
    pub fn payload(self) -> Payload<'a> {
        // Checked in `try_from`: every byte between the delimiters is below 128.
        Payload(self.0.split_at(1).1.split_at(self.0.len() - 2).0)
    }

    /// Returns the packets that send this message on `group`.
    ///
    /// A *group* is one of 16 separate streams that share a MIDI 2.0 connection. These are the
    /// packets of [`Packets::from_payload`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::sysex7::Message;
    ///
    /// let message = Message::try_from(&[0xF0, 1, 2, 3, 4, 5, 6, 7, 0xF7][..]).unwrap();
    /// // Seven data bytes need two packets.
    /// assert_eq!(message.packets(Group::MIN).len(), 2);
    /// ```
    #[must_use]
    pub fn packets(self, group: Group) -> Packets<'a> {
        Packets::from_payload(group, self.payload())
    }
}

/// The packets that send one SysEx payload, as an iterator of [`Ump`]s.
///
/// Get one from [`Message::packets`] or [`Packets::from_payload`]. [`Assembler`] does the
/// reverse.
///
/// Up to six bytes make one `Complete` packet, and an empty payload is one with no bytes. A
/// longer payload is a `Start`, any number of `Continue` and an `End`. Each carries six bytes
/// but the last, which carries one to six.
///
/// Nothing is allocated. The packets carry no timing, so you decide when each one goes out.
///
/// M2-104 section 7.7.
///
/// # Examples
///
/// ```
/// use tutti_ump::sysex7::{Packets, Payload};
/// use tutti_ump::{Form, Group, Message};
///
/// let payload = Payload::try_from(&[1; 7][..]).unwrap();
/// let mut packets = Packets::from_payload(Group::MIN, payload);
/// assert_eq!(packets.len(), 2);
/// let Ok(Message::SysEx7(_, first)) = packets.next().unwrap().decode() else { unreachable!() };
/// assert_eq!((first.form(), first.bytes().len()), (Form::Start, 6));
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
    /// Creates the packets of `payload` on `group`.
    ///
    /// # Examples
    ///
    /// See the example on [`Packets`].
    #[must_use]
    pub const fn from_payload(group: Group, payload: Payload<'a>) -> Self {
        Self {
            group,
            rest: Rest::Bytes(payload.0),
            part: Form::Complete,
            emitted: false,
        }
    }

    /// Creates the packets for one part of a message that you send in pieces.
    ///
    /// Use it when the whole message is not in memory at once. `part` says which piece `data` is:
    /// [`Start`](Form::Start) first, then any number of [`Continue`](Form::Continue), then
    /// [`End`](Form::End). [`Complete`](Form::Complete) is a whole message in one piece. Send the
    /// pieces in order.
    ///
    /// The first packet of a `Start` part is marked `Start`, and the last packet of an `End` part
    /// is marked `End`. Every packet between is a `Continue`. A part with no bytes is one packet
    /// with none.
    ///
    /// # Examples
    ///
    /// A message sent in two pieces still has one start and one end:
    ///
    /// ```
    /// use tutti_ump::midi1::U7;
    /// use tutti_ump::sysex7::Packets;
    /// use tutti_ump::{Form, Group, Message};
    ///
    /// let data = [U7::MIN; 7];
    /// let forms: Vec<Form> = Packets::from_part(Group::MIN, &data, Form::Start)
    ///     .chain(Packets::from_part(Group::MIN, &data[..1], Form::End))
    ///     .map(|ump| {
    ///         let Ok(Message::SysEx7(_, packet)) = ump.decode() else { unreachable!() };
    ///         packet.form()
    ///     })
    ///     .collect();
    /// assert_eq!(forms, [Form::Start, Form::Continue, Form::End]);
    /// ```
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

/// Joins arriving SysEx packets back into whole messages.
///
/// Give [`push`](Self::push) every packet of the stream, of any kind. When a message completes
/// you get its [`Payload`]. It borrows the assembler, so read or copy it before the next
/// `push`.
///
/// The assembler works in a buffer `B` that you provide: a `Vec<u8>`, a boxed slice or an array.
/// It never allocates or grows it. It keeps one open message for each Group, so messages on two
/// Groups may arrive interleaved. [The rules every assembler follows](crate::assembler) apply.
///
/// # Examples
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::assembler::Step;
/// use tutti_ump::sysex7::{Assembler, Message};
///
/// let wire = [0xF0, 1, 2, 3, 4, 5, 6, 7, 8, 0xF7];
/// let message = Message::try_from(&wire[..]).unwrap();
/// // Payloads of up to 16 bytes, one message at a time.
/// let mut assembler = Assembler::boxed(16, 1).unwrap();
/// let mut seen = None;
/// for packet in message.packets(Group::MIN) {
///     if let Step::Complete(payload) = assembler.push(packet) {
///         seen = Some(payload.bytes().to_vec());
///     }
/// }
/// assert_eq!(seen.unwrap(), [1, 2, 3, 4, 5, 6, 7, 8]);
/// ```
///
/// # Sizes
///
/// The buffer is `simultaneous` slots of `max_payload` bytes, and
/// [`buffer_len`](Assembler::buffer_len) multiplies the two. One slot is enough for a source
/// with a single Group, such as a MIDI 1.0 cable. Sixteen holds a message from every Group.
///
/// A long message may arrive over many calls, such as several callbacks of a device. It stays
/// open in between.
///
/// # Interrupted messages
///
/// Between the `Start` and the `End` of a message, its Group may carry only `Continue` packets
/// and System Real Time messages. Those are the timing and transport bytes, status `0xF8` to
/// `0xFF`. Any other packet of that Group ends the message, which is discarded and counted.
///
/// So a note, a System Common message, Flex Data, SysEx8 or a Mixed Data Set packet ends it. So
/// does a `Complete`, or a `Start`, which then opens a new message. Packets of other Groups may
/// come in between. So may those with no Group (message types `0x0`, Utility, and `0xF`, UMP
/// Stream) and reserved types (M2-104 section 7.7.1).
///
/// # Lost messages
///
/// Each lost message is counted once in [`losses`](Self::losses), and is never delivered cut
/// short:
///
/// - A message longer than [`max_payload`](Self::max_payload) is skipped up to its `End`.
/// - A `Start` that finds every slot taken by other Groups is skipped the same way.
/// - A `Continue` or `End` with no open message on its Group has lost its beginning.
///
/// If packets were lost before they reached you, call [`reset`](Self::reset) after pushing the
/// ones you kept. Later packets are then never joined onto a message with a gap.
#[derive(Debug)]
pub struct Assembler<B> {
    /// One sequence slot per Group; the regions are at the end of the buffer.
    pool: RegionPool<B, Slot<Open>>,
    /// A one-packet message's payload.
    single: [u8; Packet::CAPACITY],
}

/// Where a completed message lies.
#[derive(Clone, Copy)]
pub(crate) enum Done {
    /// In the buffer, from `start`.
    Region { start: usize, len: usize },
    /// In the assembler's own array.
    Single { len: usize },
}

impl Assembler<()> {
    /// Returns the buffer size, in bytes, for `simultaneous` open messages of `max_payload` bytes.
    ///
    /// A product past `usize` is `usize::MAX`, which no buffer holds.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex7::Assembler;
    ///
    /// assert_eq!(Assembler::buffer_len(256, 2), 512);
    /// ```
    #[must_use]
    pub const fn buffer_len(max_payload: usize, simultaneous: usize) -> usize {
        max_payload.saturating_mul(simultaneous)
    }
}

impl Assembler<Box<[u8]>> {
    /// Creates an assembler with a buffer of its own, allocated once.
    ///
    /// It takes payloads of up to `max_payload` bytes, with up to `simultaneous` messages open at
    /// once. Create it before you start processing.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooMany`] if `simultaneous` is more than 16, and
    /// [`CapacityError::Unallocatable`] if no buffer of that size can be allocated. Nothing is
    /// allocated for a refused size.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex7::Assembler;
    ///
    /// assert_eq!(Assembler::boxed(256, 2).unwrap().max_payload(), 256);
    /// assert!(Assembler::boxed(256, 17).is_err());
    /// ```
    pub fn boxed(max_payload: usize, simultaneous: usize) -> Result<Self, CapacityError> {
        check_count(simultaneous)?;
        let need = Assembler::buffer_len(max_payload, simultaneous);
        let mut buffer = alloc::vec::Vec::new();
        buffer
            .try_reserve_exact(need)
            .map_err(|_| CapacityError::Unallocatable { need })?;
        buffer.resize(need, 0);
        Self::new(buffer.into_boxed_slice(), max_payload, simultaneous)
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>> Assembler<B> {
    /// Creates an assembler over your `buffer`.
    ///
    /// It takes payloads of up to `max_payload` bytes, with up to `simultaneous` messages open at
    /// once, one per Group. With `simultaneous` 0 it drops and counts every message.
    ///
    /// # Errors
    ///
    /// Returns a [`CapacityError`] if `simultaneous` is more than 16, or if `buffer` is shorter
    /// than `simultaneous * max_payload` bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex7::Assembler;
    ///
    /// assert!(Assembler::new([0; 64], 32, 2).is_ok());
    /// // Three slots of 32 bytes do not fit in 64.
    /// assert!(Assembler::new([0; 64], 32, 3).is_err());
    /// ```
    pub fn new(buffer: B, max_payload: usize, simultaneous: usize) -> Result<Self, CapacityError> {
        Ok(Self {
            pool: RegionPool::new(buffer, max_payload, simultaneous, |s: &Slot<Open>| {
                s.lost(|_| ())
            })?,
            single: [0; Packet::CAPACITY],
        })
    }

    /// Creates an assembler for one message at a time, using all of `buffer`.
    ///
    /// Use it for a source with a single Group, such as a MIDI 1.0 byte stream. The longest payload
    /// is the buffer's length. It cannot fail.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sysex7::Assembler;
    ///
    /// let assembler = Assembler::with_single_message([0; 128]);
    /// assert_eq!(assembler.max_payload(), 128);
    /// ```
    pub fn with_single_message(buffer: B) -> Self {
        Self {
            pool: RegionPool::with_one_region(buffer, |s: &Slot<Open>| s.lost(|_| ())),
            single: [0; Packet::CAPACITY],
        }
    }

    /// Returns the longest payload this assembler delivers, in bytes.
    #[must_use]
    pub fn max_payload(&self) -> usize {
        self.pool.region_len()
    }

    /// Takes the next packet of the stream, of any kind. Never allocates.
    ///
    /// The answer is a [`Step`]:
    ///
    /// - [`Complete`](Step::Complete): a SysEx packet finished a message.
    /// - [`Consumed`](Step::Consumed): a SysEx packet was taken in, with nothing finished. A
    ///   malformed one, such as one claiming seven bytes, is consumed with no effect.
    /// - [`Ignored`](Step::Ignored): another kind of packet, for you to handle. It still ends its
    ///   Group's open message, unless it is System Real Time (see [`Assembler`]).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::assembler::Step;
    /// use tutti_ump::sysex7::{Assembler, Packets, Payload};
    /// use tutti_ump::{Group, Ump};
    ///
    /// let mut assembler = Assembler::with_single_message([0; 16]);
    /// let mut packets = Packets::from_payload(Group::MIN, Payload::try_from(&[1; 7][..]).unwrap());
    /// assert_eq!(assembler.push(packets.next().unwrap()), Step::Consumed);
    /// // A Note On of the same Group interrupts the message.
    /// let note_on = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
    /// assert_eq!(assembler.push(note_on), Step::Ignored);
    /// assert_eq!(assembler.losses(), tutti_units::Losses::lost(1));
    /// ```
    pub fn push(&mut self, ump: Ump) -> Step<Payload<'_>> {
        match self.take(ump) {
            Step::Ignored => Step::Ignored,
            Step::Consumed => Step::Consumed,
            Step::Complete(done) => Step::Complete(self.completed(done)),
        }
    }

    /// The message `done` names, which [`take`](Self::take) completed in the call before.
    pub(crate) fn completed(&self, done: Done) -> Payload<'_> {
        let bytes = match done {
            Done::Region { start, len } => &self.pool.buffer()[start..start + len],
            Done::Single { len } => &self.single[..len],
        };
        Payload::try_from(bytes).expect("a completed payload is 7-bit bytes")
    }

    /// [`push`](Self::push) without the borrow of the payload: where the message `ump`
    /// completes lies, if it does.
    pub(crate) fn take(&mut self, ump: Ump) -> Step<Done> {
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

    /// Drops every open message and counts each one.
    ///
    /// Call it when packets were lost before reaching you, such as when a queue overflowed, or when
    /// whatever reads the messages was reset. Never allocates.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::sysex7::{Assembler, Packets, Payload};
    ///
    /// let mut assembler = Assembler::with_single_message([0; 16]);
    /// let mut packets = Packets::from_payload(Group::MIN, Payload::try_from(&[1; 7][..]).unwrap());
    /// assembler.push(packets.next().unwrap());
    /// assembler.reset();
    /// assert_eq!(assembler.losses(), tutti_units::Losses::lost(1));
    /// ```
    pub fn reset(&mut self) {
        self.pool.reset();
    }

    /// Returns how many messages have been lost since this assembler was made.
    ///
    /// Each is counted once, when it is lost, and [`reset`](Self::reset) does not set the count
    /// back to zero. A message is lost if it:
    ///
    /// - is longer than [`max_payload`](Self::max_payload),
    /// - is interrupted by another packet of its Group,
    /// - finds no free slot,
    /// - is open at a `reset`,
    /// - or is missing its `Start`.
    ///
    /// See [the rules every assembler follows](crate::assembler).
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.pool.losses()
    }

    /// Returns how many packets have gone into messages that are still open.
    ///
    /// These are neither delivered nor counted in [`losses`](Self::losses) yet. If your source
    /// stops here, they are what it sent and nobody received.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::sysex7::{Assembler, Packets, Payload};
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
    /// // The third packet completes the message.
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

    /// Append the packet's `payload` to Group `g`'s message `open`, or, past the message's
    /// capacity, drop it whole and skip the rest of it.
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
