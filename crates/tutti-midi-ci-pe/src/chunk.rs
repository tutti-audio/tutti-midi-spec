//! Collects the chunks of Property Exchange messages that are longer than one SysEx message.
//!
//! A [`Reassembler`] collects the chunks of each message, in order, and returns the message
//! when its last chunk arrives. It does not read a clock: pass the time a chunk arrived to
//! [`Reassembler::push`], and the current time to [`Reassembler::on_timeout`]. What the spec says
//! to send in reply comes back as a [`Signal`].

use alloc::boxed::Box;
use alloc::vec::Vec;
use tutti_midi_ci::Muid;
use tutti_midi_ci::property_exchange::Chunk;
use tutti_midi_ci::property_exchange::ChunkNumber;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_ci::property_exchange::NumberOfThisChunk;
use tutti_midi_ci::property_exchange::RequestId;
use tutti_midi_ci::property_exchange::Role;
use tutti_midi_ci::timeout;
use tutti_midi_ci::timeout::earlier;
use tutti_midi_ci::timeout::has_passed;
use tutti_ump::Instant;
use tutti_units::Unit;

use crate::header;
use crate::status::{Signal, TIMEOUT};

mod split;

pub use split::{SplitError, split_message};

/// The most messages received at once from all peers: 1 to 128, the Request IDs
/// there are (M2-103 §5.3). A message past it is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a message limit (1 to 128)",
    valid = |raw| raw >= 1 && raw <= RequestId::COUNT
))]
pub struct MessageLimit(u8);

impl MessageLimit {
    /// The most there can be, 128.
    pub const MAX: u8 = RequestId::COUNT;
}

/// The most bytes buffered across all the messages being received, Header Data
/// and Property Data together (M2-103 §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a buffer limit (at least 1)", valid = |raw| raw >= 1))]
pub struct BufferLimit(usize);

/// What a [`Reassembler`] holds at most (M2-103 §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReassemblyLimits {
    /// The most messages that may be received at the same time.
    pub streams: MessageLimit,
    /// The most bytes that may be kept for all incomplete messages.
    pub bytes: BufferLimit,
}

/// What a [`Reassembler`] holds now (M2-103 §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Buffered {
    /// The number of messages being received.
    pub streams: usize,
    /// The number of bytes kept for them.
    pub bytes: usize,
}

/// Whether a transaction uses Flow Control: the Receiver acknowledges each chunk
/// before the Sender sends the next (M2-103 §15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlowControl {
    /// No acknowledgements.
    Off,
    /// An ACK for each chunk.
    On,
}

/// A message received whole (M2-103 §5.2).
#[derive(Clone, Debug, PartialEq)]
pub struct DataSet {
    /// The device that sent it.
    pub peer: Muid,
    /// Which message it is.
    pub kind: MessageKind,
    /// Its Request ID.
    pub request_id: RequestId,
    /// The Header Data, read.
    pub header: header::Data,
    /// The Property Data of all chunks, in order, still in the header's encoding.
    pub body: Vec<u8>,
}

/// What a chunk did to the message it belongs to (M2-103 §5.2).
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// The chunk is taken, or is a repeat of the last one and ignored; more is
    /// expected.
    Pending {
        /// The ACK to send back to the sender when Flow Control is on, or `None`.
        send: Option<Signal>,
    },
    /// The chunk was the last and the message is whole.
    Complete {
        /// The message.
        message: Box<DataSet>,
        /// The ACK to send back to the sender when Flow Control is on, or `None`.
        send: Option<Signal>,
    },
    /// The sender abandoned the message with a final chunk numbered 0 (M2-101
    /// §8.3): its data is dropped, and there is nothing to send.
    Abandoned,
}

/// Why a chunk is refused (M2-103 §5.2).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ReassemblyError {
    /// A first chunk for a Request ID whose message is still being received
    /// (M2-103 §5.3: an ID is reused only after its transaction is complete).
    #[error("request id {} is in use", .0.get())]
    RequestIdInUse(RequestId),
    /// A chunk after the first, or an abandoning one, for a message that was
    /// never started or has ended.
    #[error("no message of request id {} is being received", .0.get())]
    NoMessage(RequestId),
    /// A chunk that is neither the next nor a repeat of the last.
    #[error("chunk {} arrived where {} was due", .got.get(), .expected.get())]
    OutOfSequence {
        /// The number due.
        expected: ChunkNumber,
        /// The number that came.
        got: ChunkNumber,
    },
    /// A Number of Chunks in Message that disagrees with the one before it, or is
    /// smaller than the chunk's own number.
    #[error("the chunk count disagrees with the message's")]
    CountMismatch,
    /// The message would be the one past the [`MessageLimit`].
    #[error("{} messages are already being received", .0.get())]
    TooManyStreams(MessageLimit),
    /// The chunk would take the buffer past its [`BufferLimit`].
    #[error("the message would take more than {} buffered bytes", .0.get())]
    Overflow(BufferLimit),
    /// The Header Data of a complete first chunk is not a header.
    #[error("the Header Data is not valid")]
    Header(#[from] header::Error),
}

/// A refused chunk, and the signal the spec has the receiver send for it, if
/// any (M2-103 §5.2).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("a chunk was refused")]
pub struct RefusedError {
    /// Why.
    #[source]
    pub error: ReassemblyError,
    /// The reply to send back to the sender, or `None`.
    pub send: Option<Signal>,
}

impl RefusedError {
    /// A chunk refused for `error`, with nothing to send.
    const fn silent(error: ReassemblyError) -> Self {
        Self { error, send: None }
    }

    /// A chunk refused for `error`, which the receiver answers with `signal`.
    const fn with_signal(error: ReassemblyError, signal: Signal) -> Self {
        Self {
            error,
            send: Some(signal),
        }
    }

    /// A chunk of message `request_id` refused for `error`, which the receiver
    /// answers as out of sequence (M2-103 §12.2.2).
    const fn out_of_sequence(error: ReassemblyError, request_id: RequestId) -> Self {
        Self::with_signal(error, Signal::OutOfSequence { request_id })
    }
}

/// A message whose next chunk did not come in time (M2-103 §12.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Expired {
    /// The device sending it.
    pub peer: Muid,
    /// Which message it is.
    pub kind: MessageKind,
    /// What to send: [`Signal::TimeoutHasOccurred`], NAK `0x42` (§12.2.3). The message
    /// is dropped, the transaction concluded.
    pub send: Signal,
}

/// A message partly received: what [`Reassembler::incomplete`] shows of it (M2-103 §5.2).
#[derive(Clone, Copy, Debug)]
pub struct Incomplete<'a> {
    /// The Header Data, read from the first chunk.
    pub header: &'a header::Data,
    /// The Property Data of the chunks so far, as sent: before its encoding is
    /// undone.
    pub data: &'a [u8],
}

/// Which message a chunk belongs to: the peer's MUID, the [`MessageKind`] and the Request
/// ID. The two directions of a transaction use the Request ID independently, so an inquiry
/// and a reply of the same ID are different messages (M2-103 §5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    /// The device sending the message.
    pub peer: Muid,
    /// Which message it is.
    pub kind: MessageKind,
    /// Its Request ID.
    pub request_id: RequestId,
}

/// A message being received.
#[derive(Debug)]
struct Stream {
    key: Key,
    /// The Header Data, read from the first chunk.
    header: header::Data,
    data: Vec<u8>,
    header_len: usize,
    /// The total the first chunk declared.
    declared_total: Option<ChunkNumber>,
    /// The number of the last chunk taken.
    last: ChunkNumber,
    wait: Option<Instant>,
    flow: FlowControl,
}

impl Stream {
    fn bytes(&self) -> usize {
        self.header_len + self.data.len()
    }
}

/// The inbound Property Exchange messages from all peers, each collected from
/// its chunks (M2-101 §8.3, M2-103 §5.2).
///
/// A message is keyed by the peer's MUID, its Request ID and its
/// [`MessageKind`]: the two directions of a transaction use the Request ID
/// independently, so an inquiry and a reply of the same ID are different
/// messages (M2-103 §5.3).
///
/// A message ends when its last chunk comes, when a chunk numbered 0 abandons it,
/// when a chunk is out of sequence, past a limit or malformed, and when no chunk
/// follows within [`TIMEOUT`]. It does not read a clock: pass the time a chunk arrived to
/// [`push`](Self::push), and call [`on_timeout`](Self::on_timeout) when
/// [`deadline`](Self::deadline) is reached to drop the messages whose next chunk is
/// late. Only the
/// messages that have a first chunk are kept; the wait for a first chunk is the
/// transaction's.
#[derive(Debug)]
pub struct Reassembler {
    limits: ReassemblyLimits,
    streams: Vec<Stream>,
}

impl Reassembler {
    /// A reassembler that holds at most `limits`.
    #[must_use]
    pub const fn new(limits: ReassemblyLimits) -> Self {
        Self {
            limits,
            streams: Vec::new(),
        }
    }

    /// What is buffered.
    #[must_use]
    pub fn buffered(&self) -> Buffered {
        Buffered {
            streams: self.streams.len(),
            bytes: self.streams.iter().map(Stream::bytes).sum(),
        }
    }

    /// The instant the earliest message times out, or `None` when none is kept.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.streams.iter().map(|s| s.wait).fold(None, earlier)
    }

    /// Takes a chunk that arrived at `now`.
    ///
    /// The chunks of a message come in order, from 1, and the first carries the
    /// header. Chunk `n` of a message that has `n - 1` is taken. A repeat of the
    /// last chunk is ignored and, under Flow Control, acknowledged again, since
    /// the sender repeats a chunk whose ACK it did not get (M2-103 §15.5). The
    /// chunk that ends the message is the one whose Number of Chunks in Message
    /// equals its number; a message that declared a count may end earlier by
    /// naming a smaller one, and one that declared 0 (unknown) ends by naming its
    /// count (M2-101 §8.3). A message ends abandoned at a chunk numbered 0.
    ///
    /// `reply_flow` says whether the transaction uses Flow Control, for the first
    /// chunk of a reply, whose header does not say; an inquiry's header says,
    /// with `flowControl`, and either one turns it on (M2-103 §15). Under Flow
    /// Control each chunk is acknowledged with [`Signal::SendNextChunks`], and the
    /// last too when it is a Get reply, which no other message acknowledges
    /// (§15.2, §15.3).
    ///
    /// A message whose next chunk is due by `now` is dropped first, so its Request
    /// ID is free again.
    ///
    /// # Errors
    ///
    /// A [`RefusedError`]: the message the chunk belongs to is dropped when the
    /// chunk is out of sequence, has a count that disagrees, passes the buffer
    /// limit or has a bad header, and is kept when the chunk is a first chunk for
    /// an ID in use or comes past the [`MessageLimit`].
    ///
    /// # Examples
    ///
    /// A message that is one chunk is complete at once:
    ///
    /// ```
    /// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci::property_exchange::MessageKind;
    /// use tutti_midi_ci::property_exchange::RequestId;
    /// use tutti_midi_ci_pe::chunk::{
    ///     BufferLimit, FlowControl, Reassembler, ReassemblyLimits, MessageLimit, Step, split_message,
    /// };
    /// use tutti_midi_ci_pe::header::{self, ResourceName};
    /// use tutti_ump::Instant;
    ///
    /// let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
    /// let mut chunks =
    ///     split_message(RequestId::new(1).unwrap(), &header, &[], ReceivableMaximumSysExMessageSize::new(512).unwrap()).unwrap();
    /// let mut inbox = Reassembler::new(ReassemblyLimits {
    ///     streams: MessageLimit::new(4).unwrap(),
    ///     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// });
    /// let step = inbox
    ///     .push(Muid::new(7).unwrap(), MessageKind::GET_INQUIRY, chunks.remove(0), FlowControl::Off, Instant::from_micros(0))
    ///     .unwrap();
    /// assert!(matches!(step, Step::Complete { .. }));
    /// ```
    pub fn push(
        &mut self,
        peer: Muid,
        kind: MessageKind,
        chunk: Chunk,
        reply_flow: FlowControl,
        now: Instant,
    ) -> Result<Step, RefusedError> {
        let id = chunk.request_id();
        let key = Key {
            peer,
            kind,
            request_id: id,
        };
        self.streams
            .retain(|s| !(s.key == key && has_passed(s.wait, now)));
        let at = self.streams.iter().position(|s| s.key == key);
        let number = match chunk.number_of_this_chunk() {
            NumberOfThisChunk::Unknown => {
                return match at {
                    Some(at) => {
                        self.streams.remove(at);
                        Ok(Step::Abandoned)
                    }
                    None => Err(RefusedError::out_of_sequence(
                        ReassemblyError::NoMessage(id),
                        id,
                    )),
                };
            }
            NumberOfThisChunk::Number(n) => n,
        };
        let at = match (at, number == ChunkNumber::FIRST) {
            (None, true) => self.open(peer, kind, &chunk, reply_flow, now)?,
            (Some(at), true) => {
                let stream = &self.streams[at];
                // A repeat of the first chunk, before a second came.
                return if stream.last == ChunkNumber::FIRST {
                    Ok(Self::repeat(stream))
                } else {
                    Err(RefusedError::silent(ReassemblyError::RequestIdInUse(id)))
                };
            }
            (None, false) => {
                return Err(RefusedError::out_of_sequence(
                    ReassemblyError::NoMessage(id),
                    id,
                ));
            }
            (Some(at), false) => {
                let stream = &self.streams[at];
                if number == stream.last {
                    return Ok(Self::repeat(stream));
                }
                let last = stream.last;
                let expected = last.next();
                if expected != Some(number) {
                    self.streams.remove(at);
                    return Err(RefusedError::out_of_sequence(
                        ReassemblyError::OutOfSequence {
                            expected: expected.unwrap_or(last),
                            got: number,
                        },
                        id,
                    ));
                }
                at
            }
        };
        self.take(at, number, &chunk, now)
    }

    /// Opens the message a first chunk starts, and returns its place.
    fn open(
        &mut self,
        peer: Muid,
        kind: MessageKind,
        chunk: &Chunk,
        reply_flow: FlowControl,
        now: Instant,
    ) -> Result<usize, RefusedError> {
        let id = chunk.request_id();
        if self.streams.len() >= usize::from(self.limits.streams.get()) {
            return Err(RefusedError::silent(ReassemblyError::TooManyStreams(
                self.limits.streams,
            )));
        }
        let header = header::Data::try_from(chunk.header_data()).map_err(|e| {
            RefusedError::with_signal(e.into(), Signal::Malformed { request_id: id })
        })?;
        let asks = match &header {
            header::Data::Request(r)
            | header::Data::Subscription(header::Subscription::Start(r)) => r.flow_control,
            _ => FlowControl::Off,
        };
        self.streams.push(Stream {
            key: Key {
                peer,
                kind,
                request_id: id,
            },
            header,
            data: Vec::new(),
            header_len: 0,
            declared_total: chunk.number_of_chunks(),
            last: ChunkNumber::FIRST,
            wait: now.checked_add(TIMEOUT),
            flow: if reply_flow == FlowControl::On {
                FlowControl::On
            } else {
                asks
            },
        });
        Ok(self.streams.len() - 1)
    }

    /// The step for a chunk the message already has.
    fn repeat(stream: &Stream) -> Step {
        Step::Pending {
            send: (stream.flow == FlowControl::On).then_some(Signal::SendNextChunks {
                request_id: stream.key.request_id,
                chunk: stream.last,
            }),
        }
    }

    /// Adds chunk `number`, the next of the message at `at`.
    fn take(
        &mut self,
        at: usize,
        number: ChunkNumber,
        chunk: &Chunk,
        now: Instant,
    ) -> Result<Step, RefusedError> {
        let id = chunk.request_id();
        let drop_with = |this: &mut Self, refused: RefusedError| {
            this.streams.remove(at);
            Err(refused)
        };
        let stream = &self.streams[at];
        // The chunk is final when it names itself as the last; otherwise it
        // repeats the count the message began with.
        let last = match chunk.number_of_chunks() {
            Some(total) if total == number => true,
            Some(total) if total > number && stream.declared_total == chunk.number_of_chunks() => {
                false
            }
            None if stream.declared_total.is_none() => false,
            _ => {
                return drop_with(
                    self,
                    RefusedError::out_of_sequence(ReassemblyError::CountMismatch, id),
                );
            }
        };
        let others: usize = self
            .streams
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != at)
            .map(|(_, s)| s.bytes())
            .sum();
        let stream = &self.streams[at];
        let new_len = stream.bytes() + chunk.header_data().len() + chunk.property_data().len();
        if others + new_len > self.limits.bytes.get() {
            let by = if stream.key.kind.reply {
                Role::Initiator
            } else {
                Role::Responder
            };
            return drop_with(
                self,
                RefusedError::with_signal(
                    ReassemblyError::Overflow(self.limits.bytes),
                    Signal::Terminate {
                        request_id: id,
                        ended_by: by,
                    },
                ),
            );
        }
        let stream = &mut self.streams[at];
        stream.header_len += chunk.header_data().len();
        stream.data.extend_from_slice(chunk.property_data());
        stream.last = number;
        stream.wait = now.checked_add(TIMEOUT);
        let acknowledge =
            stream.flow == FlowControl::On && (!last || stream.key.kind == MessageKind::GET_REPLY);
        let send = acknowledge.then_some(Signal::SendNextChunks {
            request_id: id,
            chunk: number,
        });
        if !last {
            return Ok(Step::Pending { send });
        }
        let stream = self.streams.remove(at);
        Ok(Step::Complete {
            message: Box::new(DataSet {
                peer: stream.key.peer,
                kind: stream.key.kind,
                request_id: stream.key.request_id,
                header: stream.header,
                body: stream.data,
            }),
            send,
        })
    }

    /// Drops the messages whose next chunk is due by `now` and returns what to
    /// send for each.
    ///
    /// A chunk is due [`TIMEOUT`] after the one before it; the time between
    /// chunks is under that, so a chunk that arrives at the deadline is late
    /// (M2-103 §12.2).
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Expired>) {
        self.streams.retain(|s| {
            let due = has_passed(s.wait, now);
            if due {
                out.extend([Expired {
                    peer: s.key.peer,
                    kind: s.key.kind,
                    send: Signal::TimeoutHasOccurred {
                        request_id: s.key.request_id,
                    },
                }]);
            }
            !due
        });
    }

    /// Extends the timeout of a message by the wait its sender asked for in a
    /// Timeout Wait ACK, added to the time that is left (M2-103 §12.2.1). Returns
    /// whether the message is kept.
    pub fn extend_timeout(&mut self, key: Key, wait: timeout::Wait) -> bool {
        match self.find(key) {
            Some(stream) => {
                stream.wait = wait.extended(stream.wait);
                true
            }
            None => false,
        }
    }

    /// What has come of a message still being received: its Header Data and the
    /// Property Data so far, as sent. `None` when no such message is kept.
    #[must_use]
    pub fn incomplete(&self, key: Key) -> Option<Incomplete<'_>> {
        self.streams
            .iter()
            .find(|s| s.key == key)
            .map(|s| Incomplete {
                header: &s.header,
                data: &s.data,
            })
    }

    /// Drops a message its sender ended with a Terminate NAK (M2-103 §12.1).
    /// Returns whether it was kept.
    pub fn terminate(&mut self, key: Key) -> bool {
        let before = self.streams.len();
        self.streams.retain(|s| s.key != key);
        self.streams.len() != before
    }

    /// The NAK that asks the sender for the most recent chunk again, for a chunk
    /// the caller could not read; it names the last chunk this message took
    /// (M2-103 §15.4). `None` when no such message is kept.
    #[must_use]
    pub fn resend_request(&self, key: Key) -> Option<Signal> {
        let stream = self.streams.iter().find(|s| s.key == key)?;
        Some(Signal::ResendMostRecentChunk {
            request_id: key.request_id,
            last_good: Some(stream.last),
        })
    }

    fn find(&mut self, key: Key) -> Option<&mut Stream> {
        self.streams.iter_mut().find(|s| s.key == key)
    }
}

#[cfg(test)]
mod tests;
