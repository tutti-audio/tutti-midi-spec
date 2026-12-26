//! Where one message ends in a sequence of packets: where a batch of packets can be split
//! without breaking a message.
//!
//! A System Exclusive message (7-bit or 8-bit), a Mixed Data Set chunk, and a text of the UMP
//! Stream or of Flex Data are several packets. A batch of packets cut inside one of them leaves
//! its receiver with a message that never ends, so a cut falls only between messages.
//! [`messages`] splits a batch there, with the framing rules the assemblers
//! ([`sysex7::Assembler`](crate::sysex7::Assembler),
//! [`sysex8::Assembler`],
//! [`Assembler`](crate::mixed_data_set::Assembler),
//! [`TextAssembler`](crate::flex::TextAssembler) and
//! [`stream::TextAssembler`]) read a stream by, without
//! assembling a message.
//!
//! A packet that is not a message of several is a message on its own, as is a continuation or an
//! end with no start before it. A message of several packets ends when every sequence opened inside
//! it has closed: SysEx8 streams, and sequences on different Groups, interleave (M2-104 section
//! 7.7.1: other Groups and the groupless messages may be interspersed with a System Exclusive
//! message), so the message holds them all. A Utility packet (a JR Timestamp or Clock), a System
//! Real Time message (section 7.7.1 allows them inside a SysEx sequence; section 7.5.2 inside Flex
//! text) and a packet of a Group with no sequence open pass through an open sequence and belong to
//! the message, so a cut never falls between a packet and the timestamp that precedes the next. A
//! packet of a Group that has a sequence open and is not part of it ends the message before it
//! (section 7.7.1: it "shall terminate the System Exclusive Message").

use crate::flex;
use crate::function_block;
use crate::mixed_data_set::{Packet, Payload};
use crate::stream::{self, FunctionBlockNamePacket, Stream};
use crate::sysex8;

use crate::Form;
use crate::reserved::MaybeReserved;
use crate::{Group, Message, MessageType, Ump};

/// Which message of several packets a packet belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MessageKey {
    SysEx7(Group),
    SysEx8(Group, sysex8::StreamId),
    Text(Group, flex::Address, flex::Status),
    EndpointName,
    ProductInstanceId,
    FunctionBlockName(MaybeReserved<function_block::Number>),
}

/// A packet's place in what it is part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    /// A message of one packet.
    Whole,
    /// The first packet of a message of several.
    Opens(MessageKey),
    /// A middle packet.
    Inside(MessageKey),
    /// The last packet.
    Closes(MessageKey),
    /// A Mixed Data Set chunk header: this many payload packets follow.
    Chunk(usize),
}

const fn form(form: Form, key: MessageKey) -> Part {
    match form {
        Form::Complete => Part::Whole,
        Form::Start => Part::Opens(key),
        Form::Continue => Part::Inside(key),
        Form::End => Part::Closes(key),
    }
}

fn part(ump: Ump) -> Part {
    match ump.decode() {
        Ok(Message::SysEx7(group, packet)) => form(packet.form(), MessageKey::SysEx7(group)),
        Ok(Message::SysEx8(group, packet)) => {
            form(packet.form(), MessageKey::SysEx8(group, packet.stream_id()))
        }
        Ok(Message::MixedDataSet(_, Packet::Header(header))) => {
            Part::Chunk(usize::from(header.number_of_valid_bytes.payload_umps()))
        }
        Ok(Message::FlexData(group, data)) => match data.text() {
            Some(p) => form(p.form, MessageKey::Text(group, p.address, p.status)),
            None => Part::Whole,
        },
        Ok(Message::Stream(Stream::EndpointName(stream::Packet { form: at, bytes: _ }))) => {
            form(at, MessageKey::EndpointName)
        }
        Ok(Message::Stream(Stream::ProductInstanceId(stream::Packet { form: at, bytes: _ }))) => {
            form(at, MessageKey::ProductInstanceId)
        }
        Ok(Message::Stream(Stream::FunctionBlockName(FunctionBlockNamePacket {
            block,
            form: at,
            ..
        }))) => form(at, MessageKey::FunctionBlockName(block)),
        _ => Part::Whole,
    }
}

/// Returns how many packets at the start of `items` make up the first message.
///
/// Use it to split a batch of packets without cutting a message in two. A receiver of half a
/// message would wait for an end that never comes. `ump` picks the packet out of each item, so
/// items can carry a timestamp too.
///
/// The answer is 0 if `items` is empty, and at least 1 otherwise. A message cut off at the end
/// of `items` ends there. It reads the framing the [assemblers](crate::assembler) read, but
/// joins nothing.
///
/// # What counts as one message
///
/// A packet that is not part of a longer message is a message on its own. So is a `Continue` or
/// `End` with no `Start` before it.
///
/// A longer message ends when every sequence opened inside it has closed. SysEx8 streams, and
/// sequences on different Groups, can interleave (M2-104 section 7.7.1), and one message holds
/// them all. At most 8 can be open: a ninth ends the message before it.
///
/// Some packets pass through an open sequence and belong to the message: Utility messages such
/// as timestamps, System Real Time messages (sections 7.7.1 and 7.5.2), UMP Stream messages,
/// and packets of a Group with no open sequence. So a cut never separates a timestamp from the
/// packet after it. Any other packet of a busy Group ends the message before it (section 7.7.1:
/// it "shall terminate the System Exclusive Message").
///
/// # Examples
///
/// A two-packet message, then what is left without its `Start`:
///
/// ```
/// use tutti_ump::assembler::message_len;
/// use tutti_ump::sysex7::Packet;
/// use tutti_ump::{Form, Group, Message, Ump};
///
/// let packet = |form, data: &[u8]| {
///     Ump::from(Message::SysEx7(Group::MIN, Packet::new(form, data).unwrap()))
/// };
/// let batch = [packet(Form::Start, &[1, 2, 3, 4, 5, 6]), packet(Form::End, &[7])];
/// assert_eq!(message_len(&batch, |ump| *ump), 2);
/// assert_eq!(message_len(&batch[1..], |ump| *ump), 1);
/// ```
pub fn message_len<T>(items: &[T], ump: impl Fn(&T) -> Ump) -> usize {
    let ump = &ump;
    let Some(first) = items.first() else {
        return 0;
    };
    match part(ump(first)) {
        Part::Whole | Part::Inside(_) | Part::Closes(_) => 1,
        Part::Chunk(payloads) => {
            1 + items[1..]
                .iter()
                .take(payloads)
                .take_while(|item| {
                    matches!(
                        ump(item).decode(),
                        Ok(Message::MixedDataSet(_, Packet::Payload(Payload { .. })))
                    )
                })
                .count()
        }
        Part::Opens(key) => {
            let mut open = OpenMessages::new();
            open.push(key);
            // The last packet known to belong to the message; a packet that
            // only passes through is kept with it only if another follows.
            let mut last = 0;
            for (i, item) in items.iter().enumerate().skip(1) {
                let packet = ump(item);
                match part(packet) {
                    Part::Inside(of) if open.contains(of) => last = i,
                    Part::Closes(of) if open.contains(of) => {
                        open.remove(of);
                        last = i;
                        if open.is_empty() {
                            return i + 1;
                        }
                    }
                    Part::Opens(of) if !open.contains(of) => {
                        if !open.push(of) {
                            break;
                        }
                        last = i;
                    }
                    // What passes through an open sequence: Utility messages, System
                    // Real Time messages (not the rest of MT 1, which a sequence
                    // does not hold), UMP Stream messages (groupless), and a
                    // packet of a Group with no sequence open. Anything else ends
                    // the message.
                    _ if passes(packet, &open) => {}
                    _ => break,
                }
            }
            last + 1
        }
    }
}

/// Whether `packet`, which is no part of the sequences `open`, sits inside them.
fn passes(packet: Ump, open: &OpenMessages) -> bool {
    match packet.message_type() {
        MessageType::Utility | MessageType::Stream => true,
        // System Real Time: status 0xF8 and above.
        MessageType::System => packet.is_system_real_time() || !open.has_group_of(packet),
        _ => !open.has_group_of(packet),
    }
}

/// The sequences open inside one message: a fixed set, so the split allocates
/// nothing. SysEx8 streams, and sequences of other Groups, interleave.
struct OpenMessages {
    keys: [Option<MessageKey>; Self::MAX],
}

impl OpenMessages {
    /// More sequences than this open at once end the message before the next.
    const MAX: usize = 8;

    const fn new() -> Self {
        Self {
            keys: [None; Self::MAX],
        }
    }

    /// Opens `key`; `false` when the set is full.
    fn push(&mut self, key: MessageKey) -> bool {
        match self.keys.iter_mut().find(|slot| slot.is_none()) {
            Some(slot) => {
                *slot = Some(key);
                true
            }
            None => false,
        }
    }

    fn contains(&self, key: MessageKey) -> bool {
        self.keys.contains(&Some(key))
    }

    fn remove(&mut self, key: MessageKey) {
        if let Some(slot) = self.keys.iter_mut().find(|slot| **slot == Some(key)) {
            *slot = None;
        }
    }

    fn is_empty(&self) -> bool {
        self.keys.iter().all(Option::is_none)
    }

    /// Whether a sequence is open on the Group `packet` is on.
    fn has_group_of(&self, packet: Ump) -> bool {
        packet.group().is_some_and(|group| {
            self.keys
                .iter()
                .flatten()
                .any(|key| key.group() == Some(group))
        })
    }
}

impl MessageKey {
    /// The Group the sequence is on, for the sequences that have one.
    const fn group(self) -> Option<Group> {
        match self {
            Self::SysEx7(group) | Self::SysEx8(group, _) | Self::Text(group, ..) => Some(group),
            _ => None,
        }
    }
}

/// Returns the messages of `items` in order, each as the slice of its packets.
///
/// No slice is empty. [`message_len`] says what one message is.
///
/// # Examples
///
/// ```
/// use tutti_ump::assembler::messages;
/// use tutti_ump::sysex7::Packet;
/// use tutti_ump::{Form, Group, Message, Ump};
///
/// let packet = |form, data: &[u8]| {
///     Ump::from(Message::SysEx7(Group::MIN, Packet::new(form, data).unwrap()))
/// };
/// let batch = [
///     packet(Form::Start, &[1, 2, 3, 4, 5, 6]),
///     packet(Form::End, &[7]),
///     packet(Form::Complete, &[8]),
/// ];
/// let lens: Vec<_> = messages(&batch, |ump| *ump).map(<[Ump]>::len).collect();
/// assert_eq!(lens, [2, 1]);
/// ```
pub fn messages<T>(
    items: &[T],
    ump: impl Fn(&T) -> Ump + Clone,
) -> impl Iterator<Item = &[T]> + Clone {
    let mut rest = items;
    core::iter::from_fn(move || {
        let len = message_len(rest, &ump);
        if len == 0 {
            return None;
        }
        let (message, tail) = rest.split_at(len);
        rest = tail;
        Some(message)
    })
}

/// Returns how many packets at the start of `items` are whole messages that together cost at
/// most `budget`.
///
/// Use it where one call to a system takes a limited number of packets or words. `cost` says
/// what one item takes of `budget`, and `ump` picks the packet out of it. A message is taken
/// whole or not at all, and the first that does not fit ends the answer: nothing after it is
/// taken.
///
/// The answer is 0 if `items` is empty, or if the first message alone costs more than `budget`,
/// which no call of that size can carry. [`message_len`] says what one message is.
///
/// # Examples
///
/// Calls of at most four words:
///
/// ```
/// use tutti_ump::assembler::prefix_len;
/// use tutti_ump::Ump;
///
/// // A MIDI 2.0 key press is two words, a clock one.
/// let note = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
/// let clock = Ump::masked([0x10F8_0000, 0, 0, 0]);
/// let batch = [note, clock, note, clock];
/// assert_eq!(prefix_len(&batch, |ump| *ump, 4, |ump| ump.words().len()), 2);
/// assert_eq!(prefix_len(&batch, |ump| *ump, 1, |ump| ump.words().len()), 0);
/// ```
pub fn prefix_len<T>(
    items: &[T],
    ump: impl Fn(&T) -> Ump + Clone,
    budget: usize,
    cost: impl Fn(&T) -> usize,
) -> usize {
    let mut left = budget;
    let mut taken = 0;
    for message in messages(items, ump) {
        let spent = message
            .iter()
            .map(&cost)
            .fold(0usize, usize::saturating_add);
        let Some(rest) = left.checked_sub(spent) else {
            break;
        };
        left = rest;
        taken += message.len();
    }
    taken
}
