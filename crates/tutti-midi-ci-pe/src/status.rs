//! The numbered statuses, such as 404, and the short ACK and NAK notices around chunks
//! (M2-101 §5.10, §5.11; M2-103 §12 and §15).
//!
//! A [`Code`] is the status of a reply. A [`Signal`] is a notice about a message in progress,
//! which you turn into a MIDI-CI message with [`Signal::message`].
//!
//! # Examples
//!
//! Reading a status number:
//!
//! ```
//! use tutti_midi_ci_pe::status::{Class, Code};
//!
//! let code = Code::new(343).unwrap();
//! assert_eq!(code, Code::TooManyRequests);
//! assert_eq!(code.class(), Class::Redirection);
//! ```

use alloc::format;
use alloc::vec::Vec;
use core::time::Duration;
use tutti_midi_ci::property_exchange::Role;
use tutti_midi_derive::WireEnum;

use crate::header;

use tutti_midi_ci::Muid;
use tutti_midi_ci::ack;
use tutti_midi_ci::header::Header;
use tutti_midi_ci::management;
use tutti_midi_ci::management::StatusDetails;
use tutti_midi_ci::management::StatusMessage;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::nak;
use tutti_midi_ci::property_exchange as ci_property_exchange;
use tutti_midi_ci::property_exchange::Chunk;
use tutti_midi_ci::property_exchange::ChunkNumber;
use tutti_midi_ci::property_exchange::NumberOfThisChunk;
use tutti_midi_ci::property_exchange::RequestId;
use tutti_midi_ci::timeout;

/// The number that says how a request went, such as 200 or 404 (M2-103 §7.4.1, Table 15).
///
/// It is the `status` of a reply. Three more codes appear only in a Notify message (§12).
///
/// # Examples
///
/// From the number and back:
///
/// ```
/// use tutti_midi_ci_pe::status::Code;
///
/// assert_eq!(Code::new(404), Some(Code::ResourceNotFound));
/// assert_eq!(Code::ResourceNotFound.get(), 404);
/// assert_eq!(Code::new(299), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
#[wire_enum(repr = u16)]
pub enum Code {
    /// 200: success.
    #[wire(200)]
    Ok,
    /// 201: a Set was accepted, but the result is not guaranteed.
    #[wire(201)]
    Accepted,
    /// 341: the Resource is unavailable or something failed. Try again.
    #[wire(341)]
    ResourceCurrentlyUnavailable,
    /// 342: bad data, or the data ended unexpectedly. Try again.
    #[wire(342)]
    BadData,
    /// 343: too many requests. Try again.
    #[wire(343)]
    TooManyRequests,
    /// 400: the request is not correct.
    #[wire(400)]
    BadRequest,
    /// 403: you are not authorized to get the reply.
    #[wire(403)]
    Forbidden,
    /// 404: the Resource is not supported or not found.
    #[wire(404)]
    ResourceNotFound,
    /// 405: the Resource does not apply right now.
    #[wire(405)]
    ResourceNotAllowed,
    /// 406: Flow Control is not supported.
    #[wire(406)]
    FlowControlNotSupported,
    /// 407: Flow Control is required.
    #[wire(407)]
    FlowControlRequired,
    /// 413: the data is too large.
    #[wire(413)]
    PayloadTooLarge,
    /// 415: the type or encoding of the data is not supported.
    #[wire(415)]
    UnsupportedMediaType,
    /// 445: the data is in a version the receiver cannot read.
    #[wire(445)]
    InvalidVersionOfData,
    /// 500: an error inside the device.
    #[wire(500)]
    InternalDeviceError,
    /// 100, in a Notify only: please wait longer (M2-103 §12.2.2).
    #[wire(100)]
    TimeoutWait,
    /// 144, in a Notify only: the request is cancelled (M2-103 §12.1.3).
    #[wire(144)]
    TerminateInquiry,
    /// 408, in a Notify only: a timeout has occurred (M2-103 §12.2.4).
    #[wire(408)]
    TimeoutHasOccurred,
}

impl Code {
    /// Returns what to do about the status: success, retry, failure or notice (M2-103 Table 15).
    ///
    /// # Examples
    ///
    /// Retry one, give up on the other:
    ///
    /// ```
    /// use tutti_midi_ci_pe::status::{Class, Code};
    ///
    /// assert_eq!(Code::TooManyRequests.class(), Class::Redirection);
    /// assert_eq!(Code::ResourceNotFound.class(), Class::ClientError);
    /// ```
    #[must_use]
    pub const fn class(self) -> Class {
        match self {
            Self::Ok | Self::Accepted => Class::Success,
            Self::ResourceCurrentlyUnavailable | Self::BadData | Self::TooManyRequests => {
                Class::Redirection
            }
            Self::InternalDeviceError => Class::ServerError,
            Self::TimeoutWait | Self::TerminateInquiry | Self::TimeoutHasOccurred => Class::Notify,
            Self::BadRequest
            | Self::Forbidden
            | Self::ResourceNotFound
            | Self::ResourceNotAllowed
            | Self::FlowControlNotSupported
            | Self::FlowControlRequired
            | Self::PayloadTooLarge
            | Self::UnsupportedMediaType
            | Self::InvalidVersionOfData => Class::ClientError,
        }
    }
}

/// The group a [`Code`] belongs to, which says what the asker does next (Table 15).
///
/// See [`Code::class`] for an example.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// 200 to 299: it worked. Do not retry.
    Success,
    /// 300 to 399: try the request again.
    Redirection,
    /// 400 to 499: the request failed. Do not retry.
    ClientError,
    /// 500 to 599: a serious error in the other device.
    ServerError,
    /// A code used in a Notify message (M2-103 §12), never in a reply (§7.4.1).
    Notify,
}

/// Creates the chunk of a Notify message about the request `request_id` (M2-101 Table 39).
///
/// Its header has only `status`. It is one chunk of one, with no data.
/// [`Notify`](tutti_midi_ci::property_exchange::Notify) carries it.
///
/// # Panics
///
/// Panics if the header does not fit a chunk. The header is a few bytes, so it always fits.
///
/// # Examples
///
/// A "wait longer" notice:
///
/// ```
/// use tutti_midi_ci::property_exchange::RequestId;
/// use tutti_midi_ci_pe::status::{notify, notify_status, Code};
///
/// let chunk = notify(RequestId::new(3).unwrap(), Code::TimeoutWait);
/// assert_eq!(chunk.header_data(), br#"{"status":100}"#);
/// assert_eq!(notify_status(&chunk), Some(Code::TimeoutWait));
/// ```
#[must_use]
pub fn notify(request_id: RequestId, status: Code) -> Chunk {
    let header = format!("{{\"status\":{}}}", status.get()).into_bytes();
    Chunk::new(
        request_id,
        Some(ChunkNumber::FIRST),
        NumberOfThisChunk::Number(ChunkNumber::FIRST),
        header,
        Vec::new(),
    )
    .expect("a status header is a few bytes")
}

/// Returns the status in a chunk's header, as a Notify message carries it.
///
/// Returns `None` if the header cannot be read or has no status from the spec's list.
///
/// # Examples
///
/// A number that is not in the list:
///
/// ```
/// use tutti_midi_ci::property_exchange::{Chunk, ChunkNumber, NumberOfThisChunk, RequestId};
/// use tutti_midi_ci_pe::status::notify_status;
///
/// let chunk = Chunk::new(
///     RequestId::new(3).unwrap(),
///     Some(ChunkNumber::FIRST),
///     NumberOfThisChunk::Number(ChunkNumber::FIRST),
///     br#"{"status":299}"#.to_vec(),
///     Vec::new(),
/// )
/// .unwrap();
/// assert_eq!(notify_status(&chunk), None);
/// ```
#[must_use]
pub fn notify_status(chunk: &Chunk) -> Option<Code> {
    match header::Data::try_from(chunk.header_data()) {
        Ok(header::Data::Reply(reply)) => Some(reply.status),
        _ => None,
    }
}

/// How long to wait for a reply, or for the next chunk of a message: 3 seconds (M2-103 §12.2).
///
/// An ACK with a Timeout Wait extends it (§12.2.1).
pub const TIMEOUT: Duration = Duration::from_secs(3);

/// A short notice about a message travelling in chunks: go on, wait, send again or stop.
///
/// It travels as an ACK (a "yes" message) or a NAK (a "no" message). Each names the Request ID
/// of the exchange. [`message`](Self::message) builds the message; nothing here sends.
///
/// # Examples
///
/// Acknowledging chunk 1, and reading that acknowledgement on the other side:
///
/// ```
/// use tutti_midi_ci::header::Header;
/// use tutti_midi_ci::management;
/// use tutti_midi_ci::message::Message;
/// use tutti_midi_ci::property_exchange::{ChunkNumber, RequestId, Transaction};
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci_pe::status::Signal;
///
/// let go_on = Signal::SendNextChunks {
///     request_id: RequestId::new(5).unwrap(),
///     chunk: ChunkNumber::FIRST,
/// };
/// let header = Header::new(Muid::new(1).unwrap());
/// let message = go_on.message(Transaction::Set, header, Muid::new(2).unwrap());
///
/// let Message::Management(management::Message::Ack(ack)) = message else {
///     panic!("an ACK");
/// };
/// assert_eq!(Signal::from_ack(&ack.ack), Some((Transaction::Set, go_on)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Signal {
    /// ACK `0x10`: "keep waiting" (M2-103 §12.2.1).
    ///
    /// The sender cannot produce the reply or the next chunk in time.
    TimeoutWait {
        /// The exchange.
        request_id: RequestId,
        /// How much longer.
        wait: timeout::Wait,
        /// The chunk number, or `None` if there is no chunk yet (sent as 0).
        chunk: Option<ChunkNumber>,
    },
    /// ACK `0x11`, Flow Control: the chunk arrived, send the next (M2-103 §15.1).
    SendNextChunks {
        /// The exchange.
        request_id: RequestId,
        /// The chunk acknowledged.
        chunk: ChunkNumber,
    },
    /// NAK `0x12`, Flow Control: send the latest chunk again (M2-103 §15.4).
    ResendMostRecentChunk {
        /// The exchange.
        request_id: RequestId,
        /// The last chunk that arrived intact, or `None`.
        last_good: Option<ChunkNumber>,
    },
    /// NAK `0x20`: the exchange is cancelled, and both devices forget it (M2-103 §12.1).
    Terminate {
        /// The exchange.
        request_id: RequestId,
        /// Which device cancels it.
        ended_by: Role,
    },
    /// NAK `0x21`: the chunks are out of order and cannot be recovered.
    OutOfSequence {
        /// The exchange.
        request_id: RequestId,
    },
    /// NAK `0x41`: the message cannot be read.
    Malformed {
        /// The exchange.
        request_id: RequestId,
    },
    /// NAK `0x42`: a timeout happened (M2-103 §12.2.3).
    TimeoutHasOccurred {
        /// The exchange.
        request_id: RequestId,
    },
}

impl Signal {
    /// Returns the Request ID of the exchange.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::property_exchange::RequestId;
    /// use tutti_midi_ci_pe::status::Signal;
    ///
    /// let id = RequestId::new(5).unwrap();
    /// assert_eq!(Signal::Malformed { request_id: id }.request_id(), id);
    /// ```
    #[must_use]
    pub const fn request_id(self) -> RequestId {
        match self {
            Self::TimeoutWait { request_id, .. }
            | Self::SendNextChunks { request_id, .. }
            | Self::ResendMostRecentChunk { request_id, .. }
            | Self::Terminate { request_id, .. }
            | Self::OutOfSequence { request_id }
            | Self::Malformed { request_id }
            | Self::TimeoutHasOccurred { request_id } => request_id,
        }
    }

    /// Builds the ACK or NAK message that carries this signal.
    ///
    /// `transaction` says whether it is about a Get, a Set or a Subscription. `header` is the
    /// sender's, and `destination` the other device. The details carry the Request ID, the 14-bit
    /// chunk number and two reserved bytes (M2-101 §5.10.3).
    ///
    /// # Examples
    ///
    /// A cancellation is a NAK:
    ///
    /// ```
    /// use tutti_midi_ci::header::Header;
    /// use tutti_midi_ci::management;
    /// use tutti_midi_ci::message::Message;
    /// use tutti_midi_ci::property_exchange::{RequestId, Role, Transaction};
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci_pe::status::Signal;
    ///
    /// let stop = Signal::Terminate {
    ///     request_id: RequestId::new(5).unwrap(),
    ///     ended_by: Role::Initiator,
    /// };
    /// let header = Header::new(Muid::new(1).unwrap());
    /// let message = stop.message(Transaction::Get, header, Muid::new(2).unwrap());
    /// assert!(matches!(
    ///     message,
    ///     Message::Management(management::Message::Nak(_))
    /// ));
    /// ```
    #[must_use]
    pub fn message(
        self,
        transaction: ci_property_exchange::Transaction,
        header: Header,
        destination: Muid,
    ) -> ci_message::Message {
        let sub_id2 = ci_property_exchange::MessageKind::new(transaction, false).sub_id2();
        let detail =
            |chunk: Option<ChunkNumber>| StatusDetails::property_exchange(self.request_id(), chunk);
        let ack = |status: ack::Status, chunk| {
            ci_message::Message::Management(management::Message::Ack(management::Ack {
                header,
                destination,
                ack: StatusMessage::new(sub_id2, status).details(detail(chunk)),
            }))
        };
        let nak = |status: nak::Status, chunk| {
            ci_message::Message::Management(management::Message::Nak(management::Nak {
                header,
                destination,
                nak: StatusMessage::new(sub_id2, status).details(detail(chunk)),
            }))
        };
        match self {
            Self::TimeoutWait { wait, chunk, .. } => ack(ack::Status::TimeoutWait(wait), chunk),
            Self::SendNextChunks { chunk, .. } => {
                ack(ack::Status::FlowControlSendNextChunks, Some(chunk))
            }
            Self::ResendMostRecentChunk { last_good, .. } => {
                nak(nak::Status::FlowControlResendMostRecentChunk, last_good)
            }
            Self::Terminate { ended_by: by, .. } => {
                nak(nak::Status::TerminatesTransaction(by), None)
            }
            Self::OutOfSequence { .. } => nak(nak::Status::ChunksOutOfSequence, None),
            Self::Malformed { .. } => nak(nak::Status::Malformed, None),
            Self::TimeoutHasOccurred { .. } => nak(nak::Status::Timeout, None),
        }
    }

    /// Reads an ACK, returning the exchange it is about and the signal.
    ///
    /// Returns `None` for an ACK that is not one of Property Exchange's. See the
    /// [type's example](Signal#examples).
    #[must_use]
    pub fn from_ack(
        ack: &StatusMessage<ack::Status>,
    ) -> Option<(ci_property_exchange::Transaction, Self)> {
        let transaction =
            ci_property_exchange::Transaction::new(ack.original_transaction_sub_id2.get())?;
        let (request_id, chunk) = ack.details.as_property_exchange()?;
        let signal = match ack.status {
            ack::Status::TimeoutWait(wait) => Self::TimeoutWait {
                request_id,
                wait,
                chunk,
            },
            ack::Status::FlowControlSendNextChunks => Self::SendNextChunks {
                request_id,
                chunk: chunk?,
            },
            _ => return None,
        };
        Some((transaction, signal))
    }

    /// Reads a NAK, returning the exchange it is about and the signal.
    ///
    /// Returns `None` for a NAK that is not one of Property Exchange's.
    ///
    /// # Examples
    ///
    /// Reading a "malformed" NAK:
    ///
    /// ```
    /// use tutti_midi_ci::header::Header;
    /// use tutti_midi_ci::management;
    /// use tutti_midi_ci::message::Message;
    /// use tutti_midi_ci::property_exchange::{RequestId, Transaction};
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci_pe::status::Signal;
    ///
    /// let bad = Signal::Malformed {
    ///     request_id: RequestId::new(5).unwrap(),
    /// };
    /// let header = Header::new(Muid::new(1).unwrap());
    /// let message = bad.message(Transaction::Get, header, Muid::new(2).unwrap());
    /// let Message::Management(management::Message::Nak(nak)) = message else {
    ///     panic!("a NAK");
    /// };
    /// assert_eq!(Signal::from_nak(&nak.nak), Some((Transaction::Get, bad)));
    /// ```
    #[must_use]
    pub fn from_nak(
        nak: &StatusMessage<nak::Status>,
    ) -> Option<(ci_property_exchange::Transaction, Self)> {
        let transaction =
            ci_property_exchange::Transaction::new(nak.original_transaction_sub_id2.get())?;
        let (request_id, chunk) = nak.details.as_property_exchange()?;
        let signal = match nak.status {
            nak::Status::FlowControlResendMostRecentChunk => Self::ResendMostRecentChunk {
                request_id,
                last_good: chunk,
            },
            nak::Status::TerminatesTransaction(by) => Self::Terminate {
                request_id,
                ended_by: by,
            },
            nak::Status::ChunksOutOfSequence => Self::OutOfSequence { request_id },
            nak::Status::Malformed => Self::Malformed { request_id },
            nak::Status::Timeout => Self::TimeoutHasOccurred { request_id },
            _ => return None,
        };
        Some((transaction, signal))
    }
}

#[cfg(test)]
mod tests;
