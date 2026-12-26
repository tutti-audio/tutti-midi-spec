//! Joins and cuts Property Exchange messages that are longer than one MIDI message.
//!
//! A long message travels as numbered *chunks*. [`split_message`] cuts one up, and a
//! [`Reassembler`] joins the chunks again.
//!
//! # Examples
//!
//! Cutting a message, then joining it:
//!
//! ```
//! use tutti_midi_ci::Muid;
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
//! use tutti_midi_ci_pe::chunk::{
//!     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
//! };
//! use tutti_midi_ci_pe::header::{self, ResourceName};
//! use tutti_ump::Instant;
//!
//! let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
//! let id = RequestId::new(1).unwrap();
//! let size = ReceivableMaximumSysExMessageSize::new(128).unwrap();
//! let chunks = split_message(id, &header, b"{}", size).unwrap();
//!
//! let mut inbox = Reassembler::new(ReassemblyLimits {
//!     streams: MessageLimit::new(4).unwrap(),
//!     bytes: BufferLimit::new(1 << 16).unwrap(),
//! });
//! let peer = Muid::new(7).unwrap();
//! for chunk in chunks {
//!     let now = Instant::from_micros(0);
//!     let step = inbox.push(peer, MessageKind::SET_INQUIRY, chunk, FlowControl::Off, now);
//!     assert!(matches!(step, Ok(Step::Complete { .. })));
//! }
//! # let _ = Key { peer, kind: MessageKind::SET_INQUIRY, request_id: id };
//! ```
//!
//! This module reads no clock: you pass the time in. What the spec says to send in reply comes
//! back as a [`Signal`].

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
use crate::transaction::MAX_RESENDS;

mod split;

pub use split::{SplitError, split_message};

/// The most messages that may be arriving at once, from all devices: 1 to 128.
///
/// Each message has a *Request ID* (a number from 0 to 127 that ties its pieces together), so
/// there are 128 at most (M2-103 §5.3). One message more is refused.
///
/// # Examples
///
/// 0 and 129 are not limits:
///
/// ```
/// use tutti_midi_ci_pe::chunk::MessageLimit;
///
/// assert!(MessageLimit::new(4).is_some());
/// assert!(MessageLimit::new(0).is_none());
/// assert!(MessageLimit::new(129).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a message limit (1 to 128)",
    valid = |raw| raw >= 1 && raw <= RequestId::COUNT
))]
pub struct MessageLimit(u8);

impl MessageLimit {
    /// The largest limit, 128.
    pub const MAX: u8 = RequestId::COUNT;
}

/// The most bytes kept for all the messages still arriving, at least 1 (M2-103 §5.2).
///
/// Header and data are counted together.
///
/// # Examples
///
/// A limit of nothing is refused:
///
/// ```
/// use tutti_midi_ci_pe::chunk::BufferLimit;
///
/// assert_eq!(BufferLimit::new(65_536).map(BufferLimit::get), Some(65_536));
/// assert!(BufferLimit::new(0).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a buffer limit (at least 1)", valid = |raw| raw >= 1))]
pub struct BufferLimit(usize);

/// The limits of a [`Reassembler`] (M2-103 §5.2).
///
/// # Examples
///
/// Room for eight messages and 64 KiB:
///
/// ```
/// use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
///
/// let limits = ReassemblyLimits {
///     streams: MessageLimit::new(8).unwrap(),
///     bytes: BufferLimit::new(1 << 16).unwrap(),
/// };
/// assert_eq!(limits.streams.get(), 8);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReassemblyLimits {
    /// The most messages arriving at once.
    pub streams: MessageLimit,
    /// The most bytes kept for all of them.
    pub bytes: BufferLimit,
}

/// How much a [`Reassembler`] is keeping now (M2-103 §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Buffered {
    /// The number of messages arriving.
    pub streams: usize,
    /// The number of bytes kept for them.
    pub bytes: usize,
}

/// Whether each piece of a message is acknowledged before the next is sent (M2-103 §15).
///
/// This is *Flow Control*. It suits a receiver that needs time for each piece.
///
/// # Examples
///
/// A request asks for none unless you say so:
///
/// ```
/// use tutti_midi_ci_pe::chunk::FlowControl;
/// use tutti_midi_ci_pe::header::{Request, ResourceName};
///
/// let mut request = Request::new(ResourceName::new("State").unwrap());
/// assert_eq!(request.flow_control, FlowControl::Off);
/// request.flow_control = FlowControl::On;
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlowControl {
    /// No acknowledgements.
    Off,
    /// An ACK (an "I got it" message) for each piece.
    On,
}

/// A message that has arrived whole (M2-103 §5.2).
#[derive(Clone, Debug, PartialEq)]
pub struct DataSet {
    /// The device that sent it.
    pub peer: Muid,
    /// Which kind of message it is.
    pub kind: MessageKind,
    /// Its Request ID.
    pub request_id: RequestId,
    /// Its header.
    pub header: header::Data,
    /// The data of all the pieces in order, still encoded as the header says.
    pub body: Vec<u8>,
}

/// What one piece did to its message (M2-103 §5.2).
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// More pieces are expected. A repeat of the last piece is ignored and also gives this.
    Pending {
        /// The acknowledgement to send back, if Flow Control is on.
        send: Option<Signal>,
    },
    /// That was the last piece.
    Complete {
        /// The whole message.
        message: Box<DataSet>,
        /// The acknowledgement to send back, if Flow Control is on.
        send: Option<Signal>,
    },
    /// The sender gave up with a last piece numbered 0 (M2-101 §8.3).
    ///
    /// The data is dropped and there is nothing to send.
    Abandoned,
}

/// Why a piece was refused (M2-103 §5.2).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ReassemblyError {
    /// A first piece reuses the Request ID of a message still arriving.
    ///
    /// An id is free again only when its exchange is complete (M2-103 §5.3).
    #[error("request id {} is in use", .0.get())]
    RequestIdInUse(RequestId),
    /// A later piece, or a give-up, for a message that never started or has ended.
    #[error("no message of request id {} is being received", .0.get())]
    NoMessage(RequestId),
    /// The piece is neither the next one nor a repeat of the last.
    #[error("chunk {} arrived where {} was due", .got.get(), .expected.get())]
    OutOfSequence {
        /// The number that was due.
        expected: ChunkNumber,
        /// The number that came.
        got: ChunkNumber,
    },
    /// The total number of pieces disagrees with an earlier one, or is below this piece's number.
    #[error("the chunk count disagrees with the message's")]
    CountMismatch,
    /// Too many messages are arriving already.
    #[error("{} messages are already being received", .0.get())]
    TooManyStreams(MessageLimit),
    /// Keeping the piece would pass the byte limit.
    #[error("the message would take more than {} buffered bytes", .0.get())]
    Overflow(BufferLimit),
    /// The first piece's header cannot be read.
    #[error("the Header Data is not valid")]
    Header(#[from] header::Error),
}

/// A refused piece, and what the spec says to send back (M2-103 §5.2).
///
/// # Examples
///
/// The second piece of a message that never started:
///
/// ```
/// # use tutti_midi_ci::Muid;
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
/// # use tutti_midi_ci_pe::chunk::{
/// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
/// # };
/// # use tutti_midi_ci_pe::header::{self, ResourceName};
/// # use tutti_ump::Instant;
/// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
/// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
/// # let id = RequestId::new(1).unwrap();
/// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
/// # let mut inbox = Reassembler::new(ReassemblyLimits {
/// #     streams: MessageLimit::new(4).unwrap(),
/// #     bytes: BufferLimit::new(1 << 16).unwrap(),
/// # });
/// # let peer = Muid::new(7).unwrap();
/// # let kind = MessageKind::GET_INQUIRY;
/// # let key = Key { peer, kind, request_id: id };
/// use tutti_midi_ci_pe::chunk::ReassemblyError;
/// use tutti_midi_ci_pe::status::Signal;
///
/// let now = Instant::from_micros(0);
/// let refused = inbox
///     .push(peer, kind, chunks[1].clone(), FlowControl::Off, now)
///     .unwrap_err();
/// assert_eq!(refused.error, ReassemblyError::NoMessage(id));
/// assert_eq!(refused.send, Some(Signal::OutOfSequence { request_id: id }));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("a chunk was refused")]
pub struct RefusedError {
    /// Why it was refused.
    #[source]
    pub error: ReassemblyError,
    /// What to send back to the sender, if anything.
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

/// A message whose next piece did not come in time (M2-103 §12.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Expired {
    /// The device that was sending it.
    pub peer: Muid,
    /// Which kind of message it was.
    pub kind: MessageKind,
    /// What to send back: [`Signal::TimeoutHasOccurred`], which is NAK `0x42` (M2-103 §12.2.3).
    ///
    /// A NAK is a "no" message. The message is dropped and the exchange is over.
    pub send: Signal,
}

/// What has arrived of a message, from [`Reassembler::incomplete`] (M2-103 §5.2).
#[derive(Clone, Copy, Debug)]
pub struct Incomplete<'a> {
    /// The header, from the first piece.
    pub header: &'a header::Data,
    /// The data so far, still encoded.
    pub data: &'a [u8],
}

/// Which message a piece belongs to (M2-103 §5.3).
///
/// A request and its reply share a Request ID but are different messages, so the kind is part
/// of the key.
///
/// # Examples
///
/// The same id, two messages:
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
/// use tutti_midi_ci_pe::chunk::Key;
///
/// let peer = Muid::new(7).unwrap();
/// let request_id = RequestId::new(1).unwrap();
/// let asked = Key { peer, kind: MessageKind::GET_INQUIRY, request_id };
/// let answered = Key { kind: MessageKind::GET_REPLY, ..asked };
/// assert_ne!(asked, answered);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    /// The device sending the message.
    pub peer: Muid,
    /// Which kind of message it is.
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
    /// Times this chunk has been asked for again.
    resends: u8,
}

impl Stream {
    fn bytes(&self) -> usize {
        self.header_len + self.data.len()
    }
}

/// Joins the pieces of long messages back together (M2-101 §8.3, M2-103 §5.2).
///
/// A MIDI message has a size limit, so a long header and body arrive as numbered *chunks*. Give
/// each one to [`push`](Self::push) as it arrives. Messages from several devices may be
/// interleaved.
///
/// # Examples
///
/// Five pieces arrive, and the fifth completes the message:
///
/// ```
/// # use tutti_midi_ci::Muid;
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
/// # use tutti_midi_ci_pe::chunk::{
/// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
/// # };
/// # use tutti_midi_ci_pe::header::{self, ResourceName};
/// # use tutti_ump::Instant;
/// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
/// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
/// # let id = RequestId::new(1).unwrap();
/// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
/// # let mut inbox = Reassembler::new(ReassemblyLimits {
/// #     streams: MessageLimit::new(4).unwrap(),
/// #     bytes: BufferLimit::new(1 << 16).unwrap(),
/// # });
/// # let peer = Muid::new(7).unwrap();
/// # let kind = MessageKind::GET_INQUIRY;
/// # let key = Key { peer, kind, request_id: id };
/// assert_eq!(chunks.len(), 5);
/// let mut message = None;
/// for chunk in chunks {
///     let now = Instant::from_micros(0);
///     match inbox.push(peer, kind, chunk, FlowControl::Off, now).unwrap() {
///         Step::Complete { message: whole, .. } => message = Some(whole),
///         _ => assert!(message.is_none()),
///     }
/// }
/// assert_eq!(message.unwrap().body, [b' '; 400]);
/// assert_eq!(inbox.buffered().streams, 0);
/// ```
///
/// # When a message is dropped
///
/// A message ends with its last piece, or with a piece numbered 0 that gives it up. It is also
/// dropped by a piece out of order, over a limit or unreadable.
///
/// It is dropped as well if no piece follows within [`TIMEOUT`]. No clock is read here: pass in
/// the time, and call [`on_timeout`](Self::on_timeout) at [`deadline`](Self::deadline).
///
/// Only messages whose first piece has arrived are tracked. Waiting for a first piece is up to
/// whoever asked.
#[derive(Debug)]
pub struct Reassembler {
    limits: ReassemblyLimits,
    streams: Vec<Stream>,
}

impl Reassembler {
    /// Creates an empty reassembler with these limits.
    ///
    /// See the [type's example](Reassembler#examples).
    #[must_use]
    pub const fn new(limits: ReassemblyLimits) -> Self {
        Self {
            limits,
            streams: Vec::new(),
        }
    }

    /// Returns how many messages and bytes are being kept.
    ///
    /// # Examples
    ///
    /// After the first piece of a long message:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
    /// # use tutti_midi_ci_pe::chunk::{
    /// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
    /// # };
    /// # use tutti_midi_ci_pe::header::{self, ResourceName};
    /// # use tutti_ump::Instant;
    /// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
    /// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// # let id = RequestId::new(1).unwrap();
    /// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
    /// # let mut inbox = Reassembler::new(ReassemblyLimits {
    /// #     streams: MessageLimit::new(4).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # });
    /// # let peer = Muid::new(7).unwrap();
    /// # let kind = MessageKind::GET_INQUIRY;
    /// # let key = Key { peer, kind, request_id: id };
    /// // The first piece of a long message arrives at time 0.
    /// let start = Instant::from_micros(0);
    /// inbox.push(peer, kind, chunks[0].clone(), FlowControl::Off, start).unwrap();
    ///
    /// assert_eq!(inbox.buffered().streams, 1);
    /// assert!(inbox.buffered().bytes > 0);
    /// ```
    #[must_use]
    pub fn buffered(&self) -> Buffered {
        Buffered {
            streams: self.streams.len(),
            bytes: self.streams.iter().map(Stream::bytes).sum(),
        }
    }

    /// Returns when the first message will time out, or `None` if none is arriving.
    ///
    /// # Examples
    ///
    /// Three seconds after the last piece:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
    /// # use tutti_midi_ci_pe::chunk::{
    /// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
    /// # };
    /// # use tutti_midi_ci_pe::header::{self, ResourceName};
    /// # use tutti_ump::Instant;
    /// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
    /// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// # let id = RequestId::new(1).unwrap();
    /// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
    /// # let mut inbox = Reassembler::new(ReassemblyLimits {
    /// #     streams: MessageLimit::new(4).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # });
    /// # let peer = Muid::new(7).unwrap();
    /// # let kind = MessageKind::GET_INQUIRY;
    /// # let key = Key { peer, kind, request_id: id };
    /// assert_eq!(inbox.deadline(), None);
    /// // The first piece of a long message arrives at time 0.
    /// let start = Instant::from_micros(0);
    /// inbox.push(peer, kind, chunks[0].clone(), FlowControl::Off, start).unwrap();
    /// assert_eq!(inbox.deadline(), Some(Instant::from_micros(3_000_000)));
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.streams.iter().map(|s| s.wait).fold(None, earlier)
    }

    /// Takes one piece that arrived at `now`.
    ///
    /// Pieces come in order from number 1, and only the first carries the header. A repeat of the
    /// last piece is ignored. Under Flow Control it is acknowledged again, because a sender repeats
    /// a piece whose ACK was lost (M2-103 §15.5).
    ///
    /// The last piece is the one whose total equals its own number. A sender may end early by
    /// giving a smaller total. One that gave 0 (unknown) ends by giving the real total (M2-101
    /// §8.3).
    ///
    /// `reply_flow` turns Flow Control on for a reply, whose header cannot say. A request says it
    /// with `flowControl`, and either one turns it on (M2-103 §15).
    ///
    /// With Flow Control, each piece is acknowledged with [`Signal::SendNextChunks`]. The last one
    /// is too if it is a reply to a Get, since no other message confirms it (§15.2, §15.3).
    ///
    /// A message that has already timed out at `now` is dropped first, so its id is free again.
    ///
    /// # Errors
    ///
    /// Returns a [`RefusedError`] that says what to send back. The message is dropped if the piece
    /// is out of order, gives a total that disagrees, passes the byte limit or has a bad header.
    ///
    /// It is kept if the piece is a first piece for an id in use. A first piece beyond the
    /// [`MessageLimit`] leaves the others as they are.
    ///
    /// Under Flow Control a piece that went missing does not drop the message. The step asks for
    /// the last one again, three times at most (M2-103 §15.4).
    ///
    /// # Examples
    ///
    /// A message of one piece, under Flow Control:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
    /// # use tutti_midi_ci_pe::chunk::{
    /// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
    /// # };
    /// # use tutti_midi_ci_pe::header::{self, ResourceName};
    /// # use tutti_ump::Instant;
    /// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
    /// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// # let id = RequestId::new(1).unwrap();
    /// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
    /// # let mut inbox = Reassembler::new(ReassemblyLimits {
    /// #     streams: MessageLimit::new(4).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # });
    /// # let peer = Muid::new(7).unwrap();
    /// # let kind = MessageKind::GET_INQUIRY;
    /// # let key = Key { peer, kind, request_id: id };
    /// use tutti_midi_ci_pe::status::Signal;
    ///
    /// let one = split_message(id, &header, &[], max).unwrap().remove(0);
    /// let now = Instant::from_micros(0);
    /// let step = inbox
    ///     .push(peer, MessageKind::GET_REPLY, one, FlowControl::On, now)
    ///     .unwrap();
    /// let Step::Complete { send, .. } = step else {
    ///     panic!("one piece is the whole message");
    /// };
    /// assert!(matches!(send, Some(Signal::SendNextChunks { .. })));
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
                    // §15.4: under Flow Control a chunk that went missing is asked for again,
                    // so the message is kept, a bounded number of times.
                    let stream = &mut self.streams[at];
                    if stream.flow == FlowControl::On
                        && expected.is_some_and(|wanted| number > wanted)
                        && stream.resends < MAX_RESENDS
                    {
                        stream.resends += 1;
                        stream.wait = now.checked_add(TIMEOUT);
                        return Ok(Step::Pending {
                            send: self.resend_request(key),
                        });
                    }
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
            resends: 0,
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
        stream.resends = 0;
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

    /// Drops the messages that have timed out at `now`, and adds one [`Expired`] to `out` for each.
    ///
    /// A piece is due [`TIMEOUT`] after the one before. A piece that arrives exactly then is late
    /// (M2-103 §12.2).
    ///
    /// # Examples
    ///
    /// One microsecond early, then on time:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
    /// # use tutti_midi_ci_pe::chunk::{
    /// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
    /// # };
    /// # use tutti_midi_ci_pe::header::{self, ResourceName};
    /// # use tutti_ump::Instant;
    /// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
    /// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// # let id = RequestId::new(1).unwrap();
    /// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
    /// # let mut inbox = Reassembler::new(ReassemblyLimits {
    /// #     streams: MessageLimit::new(4).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # });
    /// # let peer = Muid::new(7).unwrap();
    /// # let kind = MessageKind::GET_INQUIRY;
    /// # let key = Key { peer, kind, request_id: id };
    /// // The first piece of a long message arrives at time 0.
    /// let start = Instant::from_micros(0);
    /// inbox.push(peer, kind, chunks[0].clone(), FlowControl::Off, start).unwrap();
    /// let mut expired = Vec::new();
    ///
    /// inbox.on_timeout(Instant::from_micros(2_999_999), &mut expired);
    /// assert!(expired.is_empty());
    ///
    /// inbox.on_timeout(Instant::from_micros(3_000_000), &mut expired);
    /// assert_eq!(expired.len(), 1);
    /// assert_eq!(inbox.buffered().streams, 0);
    /// ```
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

    /// Gives a message more time, and returns whether it is still tracked.
    ///
    /// A sender asks for this with a Timeout Wait ACK. The wait is added to the time left
    /// (M2-103 §12.2.1).
    ///
    /// # Examples
    ///
    /// One more second, on top of the three:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
    /// # use tutti_midi_ci_pe::chunk::{
    /// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
    /// # };
    /// # use tutti_midi_ci_pe::header::{self, ResourceName};
    /// # use tutti_ump::Instant;
    /// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
    /// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// # let id = RequestId::new(1).unwrap();
    /// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
    /// # let mut inbox = Reassembler::new(ReassemblyLimits {
    /// #     streams: MessageLimit::new(4).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # });
    /// # let peer = Muid::new(7).unwrap();
    /// # let kind = MessageKind::GET_INQUIRY;
    /// # let key = Key { peer, kind, request_id: id };
    /// use tutti_midi_ci::timeout::Wait;
    ///
    /// // The first piece of a long message arrives at time 0.
    /// let start = Instant::from_micros(0);
    /// inbox.push(peer, kind, chunks[0].clone(), FlowControl::Off, start).unwrap();
    /// // A wait is counted in tenths of a second.
    /// assert!(inbox.extend_timeout(key, Wait::new(10).unwrap()));
    /// assert_eq!(inbox.deadline(), Some(Instant::from_micros(4_000_000)));
    /// ```
    pub fn extend_timeout(&mut self, key: Key, wait: timeout::Wait) -> bool {
        match self.find(key) {
            Some(stream) => {
                stream.wait = wait.extended(stream.wait);
                true
            }
            None => false,
        }
    }

    /// Returns the header and the data so far of a message still arriving, or `None`.
    ///
    /// # Examples
    ///
    /// The header can be read before the message is whole:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
    /// # use tutti_midi_ci_pe::chunk::{
    /// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
    /// # };
    /// # use tutti_midi_ci_pe::header::{self, ResourceName};
    /// # use tutti_ump::Instant;
    /// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
    /// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// # let id = RequestId::new(1).unwrap();
    /// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
    /// # let mut inbox = Reassembler::new(ReassemblyLimits {
    /// #     streams: MessageLimit::new(4).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # });
    /// # let peer = Muid::new(7).unwrap();
    /// # let kind = MessageKind::GET_INQUIRY;
    /// # let key = Key { peer, kind, request_id: id };
    /// // The first piece of a long message arrives at time 0.
    /// let start = Instant::from_micros(0);
    /// inbox.push(peer, kind, chunks[0].clone(), FlowControl::Off, start).unwrap();
    ///
    /// let partly = inbox.incomplete(key).unwrap();
    /// assert_eq!(partly.header, &header);
    /// assert!(partly.data.len() < 400);
    /// ```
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

    /// Drops a message whose sender cancelled it, and returns whether it was tracked.
    ///
    /// A sender cancels with a Terminate NAK (M2-103 §12.1).
    ///
    /// # Examples
    ///
    /// The second call finds nothing:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
    /// # use tutti_midi_ci_pe::chunk::{
    /// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
    /// # };
    /// # use tutti_midi_ci_pe::header::{self, ResourceName};
    /// # use tutti_ump::Instant;
    /// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
    /// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// # let id = RequestId::new(1).unwrap();
    /// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
    /// # let mut inbox = Reassembler::new(ReassemblyLimits {
    /// #     streams: MessageLimit::new(4).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # });
    /// # let peer = Muid::new(7).unwrap();
    /// # let kind = MessageKind::GET_INQUIRY;
    /// # let key = Key { peer, kind, request_id: id };
    /// // The first piece of a long message arrives at time 0.
    /// let start = Instant::from_micros(0);
    /// inbox.push(peer, kind, chunks[0].clone(), FlowControl::Off, start).unwrap();
    ///
    /// assert!(inbox.terminate(key));
    /// assert!(!inbox.terminate(key));
    /// ```
    pub fn terminate(&mut self, key: Key) -> bool {
        let before = self.streams.len();
        self.streams.retain(|s| s.key != key);
        self.streams.len() != before
    }

    /// Returns the request to send the latest piece again, or `None` if the message is not tracked.
    ///
    /// Use it for a piece you could not read. It names the last piece that did arrive (M2-103
    /// §15.4).
    ///
    /// # Examples
    ///
    /// After piece 1, the request names piece 1:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::property_exchange::{MessageKind, RequestId};
    /// # use tutti_midi_ci_pe::chunk::{
    /// #     split_message, BufferLimit, FlowControl, Key, MessageLimit, Reassembler, ReassemblyLimits, Step,
    /// # };
    /// # use tutti_midi_ci_pe::header::{self, ResourceName};
    /// # use tutti_ump::Instant;
    /// # let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
    /// # let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// # let id = RequestId::new(1).unwrap();
    /// # let chunks = split_message(id, &header, &[b' '; 400], max).unwrap();
    /// # let mut inbox = Reassembler::new(ReassemblyLimits {
    /// #     streams: MessageLimit::new(4).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # });
    /// # let peer = Muid::new(7).unwrap();
    /// # let kind = MessageKind::GET_INQUIRY;
    /// # let key = Key { peer, kind, request_id: id };
    /// use tutti_midi_ci::property_exchange::ChunkNumber;
    /// use tutti_midi_ci_pe::status::Signal;
    ///
    /// assert_eq!(inbox.resend_request(key), None);
    /// // The first piece of a long message arrives at time 0.
    /// let start = Instant::from_micros(0);
    /// inbox.push(peer, kind, chunks[0].clone(), FlowControl::Off, start).unwrap();
    /// assert_eq!(
    ///     inbox.resend_request(key),
    ///     Some(Signal::ResendMostRecentChunk {
    ///         request_id: id,
    ///         last_good: Some(ChunkNumber::FIRST),
    ///     })
    /// );
    /// ```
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
