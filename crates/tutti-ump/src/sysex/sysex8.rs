//! System Exclusive 8 (M2-104 section 7.8): a complete message,
//! [`Sysex8Packets`] that writes it as packets, and [`Sysex8Assembler`] that
//! reads packets back into it.

use core::iter::FusedIterator;

use super::{Sysex8Packet, Sysex8StreamId};
use crate::lanes::{Entry, LaneCountError, LanePool, Slot, Step};
use crate::{Data128, Form, Message, MessageType, MidiGroup, Ump};
use tutti_units::Losses;

/// The data bytes one packet carries after the Stream ID: 13 of the 14 bytes
/// `# of bytes` counts.
const BYTES_PER_PACKET: usize = 13;

/// A received System Exclusive 8 message (section 7.8), which a
/// [`Sysex8Assembler`] hands back: the Group and Stream ID it travelled on
/// and its bytes after the Stream ID, which begin with the Manufacturer ID,
/// Device ID and Sub IDs of the message's protocol and are not interpreted
/// here.
///
/// Any byte value is data: that is the point of SysEx8. The Stream ID is the
/// byte the sender wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sysex8Message<'a> {
    /// The Group it travelled on.
    pub group: MidiGroup,
    /// The stream it was on: messages of different streams interleave.
    pub stream_id: Sysex8StreamId,
    /// The message's bytes after the Stream ID.
    pub payload: &'a [u8],
}

/// The packets of one SysEx 8 message (section 7.8) on a Stream ID the caller
/// chose.
///
/// Which Stream ID a message takes, and that two open messages never share one
/// (section 7.8, "Stream id"), is the caller's: this writes the packets of the
/// one it is given.
///
/// A payload of up to 13 bytes is one `Complete` packet (an empty one is a
/// `Complete` that holds the Stream ID alone, `# of bytes` 1). A longer one is
/// a `Start`, any number of `Continue`, then an `End`, each carrying 13 bytes
/// but the last, which carries one to 13. The packets carry no timing and
/// nothing is allocated. [`Sysex8Assembler`] is the inverse.
///
/// A message dropped part-way is open on the receiver until an
/// [`abort`](Self::abort) or [`end_early`](Self::end_early) ends it (section
/// 7.8.1).
///
/// ```
/// use tutti_ump::{Data128, Message, MidiGroup, Form};
/// use tutti_ump::sysex::{Sysex8Packets, Sysex8StreamId};
///
/// let mut packets = Sysex8Packets::new(MidiGroup::MIN, Sysex8StreamId::new(0), &[0xFF; 14]);
/// assert_eq!(packets.len(), 2);
/// let Ok(Message::Data128(_, Data128::Sysex8(first))) = packets.next().unwrap().decode() else {
///     unreachable!()
/// };
/// assert_eq!(first.status(), Form::Start);
/// ```
#[derive(Clone, Debug)]
#[must_use = "packets are written by iterating"]
pub struct Sysex8Packets<'a> {
    stream_id: Sysex8StreamId,
    group: MidiGroup,
    rest: &'a [u8],
    /// Whether a packet has been yielded, so an empty payload is one packet.
    started: bool,
}

impl<'a> Sysex8Packets<'a> {
    /// The packets of `payload` (the bytes after the Stream ID) as one message of
    /// `stream_id` on `group`.
    pub const fn new(group: MidiGroup, stream_id: Sysex8StreamId, payload: &'a [u8]) -> Self {
        Self {
            stream_id,
            group,
            rest: payload,
            started: false,
        }
    }
}

impl Iterator for Sysex8Packets<'_> {
    type Item = Ump;

    fn next(&mut self) -> Option<Ump> {
        if self.started && self.rest.is_empty() {
            return None;
        }
        let (packet, rest) = Sysex8Packet::take(self.started, self.stream_id, self.rest);
        self.rest = rest;
        self.started = true;
        Some(Ump::from(Message::Data128(
            self.group,
            Data128::Sysex8(packet),
        )))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = match (self.started, self.rest.len()) {
            (true, 0) => 0,
            (_, len) => len.div_ceil(BYTES_PER_PACKET).max(1),
        };
        (n, Some(n))
    }
}

impl Sysex8Packets<'_> {
    /// End the message with the abort of section 7.8.1: an End with all data
    /// bytes zero and `# of bytes` `0xF`, for "the previous data is an
    /// incomplete message, or the resulting quality of previous data is
    /// unknown". Written after the packets yielded so far.
    pub fn abort(self) -> Ump {
        Ump::from(Message::Data128(
            self.group,
            Data128::Sysex8Abort {
                stream_id: self.stream_id,
            },
        ))
    }

    /// End the message early (section 7.8.1): an End with all data bytes zero
    /// and `# of bytes` `0x1`, for "the Sender knows that the previous data in
    /// the SysEx8 message is valid"; the Stream ID alone is valid and no
    /// further data is included. Written after the packets yielded so far.
    pub fn end_early(self) -> Ump {
        // An End with no data bytes: `# of bytes` 1, the Stream ID alone.
        let (packet, _) = Sysex8Packet::take(true, self.stream_id, &[]);
        Ump::from(Message::Data128(self.group, Data128::Sysex8(packet)))
    }
}

impl ExactSizeIterator for Sysex8Packets<'_> {}
impl FusedIterator for Sysex8Packets<'_> {}

/// Reassembles System Exclusive 8 packets (section 7.8) that
/// [`Sysex8Packets`] writes into whole messages, in a buffer the caller owns
/// and that is never grown. It allocates nothing.
///
/// A consumer feeds every UMP of its stream to [`push`](Self::push). The
/// assembler reads the System Exclusive 8 packets and answers
/// [`Step::Unrelated`] to the rest (a Mixed Data Set UMP included). A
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
///   `Complete` leaves the lane skipping the dropped message's tail.
/// - **A `Continue` or `End` with no open message on its stream is a lost
///   message, counted once:** a `Continue` skips the stream's packets up to
///   the next `End`.
/// - **An `End` with `# of bytes` 0xF aborts the stream's message** (section
///   7.8.1): the open message is dropped, counted; an abort with nothing open
///   counts nothing, the sender having cancelled it. An `End` whose `# of
///   bytes` is 1 is a normal one with no data.
/// - **A packet whose `# of bytes` is 0, or 0xF outside an `End`,** is not a
///   packet (section 7.8): it is [`Step::Held`] and has no other
///   effect.
/// - **Over capacity the whole message is dropped,** never cut: more than
///   `max_payload` bytes, or no free lane. Its remaining packets are skipped
///   up to its `End`, uncounted.
///
/// At most `lanes` messages are open at once (at most sixteen); a lost
/// message that is still being skipped holds one too, which a new message
/// takes when no lane is free (the skipped message's `End`, arriving after,
/// then counts as a lost head of its own). When every lane holds an open
/// message, a packet of a message with no lane is counted on its own, so
/// [`dropped`](Self::dropped) can exceed the messages lost.
///
/// ```
/// use tutti_ump::{MidiGroup, Step};
/// use tutti_ump::sysex::{Sysex8Assembler, Sysex8Packets, Sysex8StreamId};
///
/// let mut assembler = Sysex8Assembler::new([0u8; 64], 64, 1).unwrap();
/// let mut done = 0;
/// for ump in Sysex8Packets::new(MidiGroup::MIN, Sysex8StreamId::new(0), &[0x80; 40]) {
///     if let Step::Complete(whole) = assembler.push(ump) {
///         assert_eq!((whole.stream_id.get(), whole.payload), (0, &[0x80; 40][..]));
///         done += 1;
///     }
/// }
/// assert_eq!(done, 1);
/// ```
#[derive(Debug)]
pub struct Sysex8Assembler<B> {
    /// One lane per open stream, the lane's slot naming the stream.
    pool: LanePool<B, Entry<Sysex8StreamId, Slot<usize>>>,
    /// A `Complete` packet's bytes, which have no lane.
    single: [u8; BYTES_PER_PACKET],
}

impl<B: AsRef<[u8]> + AsMut<[u8]>> Sysex8Assembler<B> {
    /// An assembler over `buf` for messages of up to `max_payload` bytes after
    /// the Stream ID, with up to `lanes` open at once (at most sixteen). It
    /// needs `lanes * max_payload` bytes.
    ///
    /// # Errors
    ///
    /// [`LaneCountError`] for more than sixteen lanes, or a buffer shorter than
    /// `lanes * max_payload`.
    pub fn new(buf: B, max_payload: usize, lanes: usize) -> Result<Self, LaneCountError> {
        let pool = LanePool::new(
            buf,
            max_payload,
            lanes,
            |e: &Entry<Sysex8StreamId, Slot<usize>>| e.lost(|_| ()),
        )?;
        Ok(Self {
            pool,
            single: [0; BYTES_PER_PACKET],
        })
    }

    /// The buffer length that holds `lanes` open messages of `max_payload`
    /// bytes.
    #[must_use]
    pub const fn room_for(max_payload: usize, lanes: usize) -> usize {
        max_payload * lanes
    }

    /// Messages lost since this assembler was made, each counted once, when it
    /// is lost, however it broke (see [the rules every assembler
    /// follows](crate#assemblers)): over capacity, interrupted by a new `Start`
    /// or `Complete` on their stream, aborted (section 7.8.1), missing their
    /// `Start`, open at a [`lost_tail`](Self::lost_tail), or found no lane.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.pool.dropped()
    }

    /// An upstream queue dropped UMPs after the ones just pushed, or the
    /// consumer was reset: drop every open message, counted once each; the
    /// rest of each is skipped uncounted.
    pub fn lost_tail(&mut self) {
        self.pool.lost_tail();
    }

    /// Take in one UMP of the stream, whatever it is. Never allocates.
    pub fn push(&mut self, ump: Ump) -> Step<Sysex8Message<'_>> {
        match ump.decode() {
            Ok(Message::Data128(group, Data128::Sysex8(p))) => self.packet(group, &p),
            Ok(Message::Data128(group, Data128::Sysex8Abort { stream_id })) => {
                self.abort(group, stream_id);
                Step::Held
            }
            // Status 0 to 3 of type 5 with a `# of bytes` that is no count.
            Err(_) if ump.message_type() == MessageType::Data128 && ump.status_nibble() <= 0x3 => {
                Step::Held
            }
            _ => Step::Unrelated,
        }
    }

    fn find(&self, group: MidiGroup, stream_id: Sysex8StreamId) -> Option<usize> {
        self.pool.find_key(group, stream_id)
    }

    fn set(&mut self, i: usize, group: MidiGroup, stream_id: Sysex8StreamId, run: Slot<usize>) {
        self.pool.set_key(i, group, stream_id, run);
    }

    /// The stream's message ends with an abort `End`: counted if it was being
    /// collected. The sender cancelled it, so an abort with nothing open
    /// counts nothing, and the stream has nothing left to skip.
    fn abort(&mut self, group: MidiGroup, stream_id: Sysex8StreamId) {
        if let Some(i) = self.find(group, stream_id) {
            self.pool.supersede(i);
        }
    }

    fn packet(&mut self, group: MidiGroup, p: &Sysex8Packet) -> Step<Sysex8Message<'_>> {
        let stream_id = p.stream_id();
        let bytes = p.bytes();
        match p.status() {
            Form::Complete => {
                if let Some(i) = self.find(group, stream_id) {
                    self.pool.lose(i);
                }
                if bytes.len() > self.pool.lane_len() {
                    self.pool.count_drop();
                    return Step::Held;
                }
                self.single[..bytes.len()].copy_from_slice(bytes);
                Step::Complete(Sysex8Message {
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
                    return Step::Held;
                };
                self.set(i, group, stream_id, Slot::Assembling(0));
                self.extend(i, group, stream_id, 0, bytes);
                Step::Held
            }
            Form::Continue => {
                match self.find(group, stream_id) {
                    Some(i) => {
                        if let Some(Entry {
                            run: Slot::Assembling(len),
                            ..
                        }) = self.pool.slot(i)
                        {
                            self.extend(i, group, stream_id, len, bytes);
                        }
                    }
                    None => self.orphan(group, stream_id),
                }
                Step::Held
            }
            Form::End => {
                let Some(i) = self.find(group, stream_id) else {
                    self.pool.count_drop();
                    return Step::Held;
                };
                match self.pool.slot(i) {
                    Some(Entry {
                        run: Slot::Assembling(len),
                        ..
                    }) => {
                        self.extend(i, group, stream_id, len, bytes);
                        let Some(Entry {
                            run: Slot::Assembling(len),
                            ..
                        }) = self.pool.slot(i)
                        else {
                            self.pool.clear(i);
                            return Step::Held;
                        };
                        self.pool.clear(i);
                        Step::Complete(Sysex8Message {
                            group,
                            stream_id,
                            payload: &self.pool.lane(i)[..len],
                        })
                    }
                    _ => {
                        self.pool.clear(i);
                        Step::Held
                    }
                }
            }
        }
    }

    /// A `Continue` with no message open: counted, and its stream skipped to
    /// the `End` if a lane is free to remember it.
    fn orphan(&mut self, group: MidiGroup, stream_id: Sysex8StreamId) {
        self.pool.count_drop();
        if let Some(i) = self.pool.free() {
            self.set(i, group, stream_id, Slot::Discarding(()));
        }
    }

    /// Append `bytes` to the message of `len` bytes in lane `i`, or drop it
    /// whole past capacity.
    fn extend(
        &mut self,
        i: usize,
        group: MidiGroup,
        stream_id: Sysex8StreamId,
        len: usize,
        bytes: &[u8],
    ) {
        if len + bytes.len() > self.pool.lane_len() {
            self.pool.drop_whole_key(i, group, stream_id, ());
            return;
        }
        self.pool.lane_mut(i)[len..len + bytes.len()].copy_from_slice(bytes);
        self.set(i, group, stream_id, Slot::Assembling(len + bytes.len()));
    }
}
