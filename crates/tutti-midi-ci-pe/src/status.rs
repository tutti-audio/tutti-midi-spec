//! The ACK and NAK messages Property Exchange uses around chunks: the Timeout
//! Wait, the Flow Control acknowledgement and the resend request, and the
//! notices that end a transaction (M2-101 §5.10, §5.11; M2-103 §12 and §15).
//!
//! A [`Signal`] is the value of one of them. It is built by the reassembler
//! and turned into an ACK or a NAK ([`StatusMessage`]) with [`Signal::message`]; nothing
//! here sends.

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

/// The `status` of a Reply (§7.4.1, Table 15), and the three codes a Notify
/// message uses (§12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
#[wire_enum(repr = u16)]
pub enum Code {
    /// 200: success.
    #[wire(200)]
    Ok,
    /// 201: a Set Property Data is accepted, with no guarantee of the result.
    #[wire(201)]
    Accepted,
    /// 341: the Resource is unavailable or an error occurred; retry.
    #[wire(341)]
    ResourceCurrentlyUnavailable,
    /// 342: bad data or an unexpected end of the data set; retry.
    #[wire(342)]
    BadData,
    /// 343: too many requests; retry.
    #[wire(343)]
    TooManyRequests,
    /// 400: the request data is not correct.
    #[wire(400)]
    BadRequest,
    /// 403: the reply is not available under the Authorization.
    #[wire(403)]
    Forbidden,
    /// 404: the Resource is not supported or found.
    #[wire(404)]
    ResourceNotFound,
    /// 405: the Resource is not applicable at this time.
    #[wire(405)]
    ResourceNotAllowed,
    /// 406: Flow Control is not supported.
    #[wire(406)]
    FlowControlNotSupported,
    /// 407: Flow Control is required.
    #[wire(407)]
    FlowControlRequired,
    /// 413: the payload is too large.
    #[wire(413)]
    PayloadTooLarge,
    /// 415: an unsupported media type or encoding.
    #[wire(415)]
    UnsupportedMediaType,
    /// 445: the data format is a version the receiver cannot support.
    #[wire(445)]
    InvalidVersionOfData,
    /// 500: an internal device error.
    #[wire(500)]
    InternalDeviceError,
    /// 100: Notify, a timeout wait (§12.2.2).
    #[wire(100)]
    TimeoutWait,
    /// 144: Notify, terminate the inquiry (§12.1.3).
    #[wire(144)]
    TerminateInquiry,
    /// 408: Notify, a timeout has occurred (§12.2.4).
    #[wire(408)]
    TimeoutHasOccurred,
}

impl Code {
    /// Returns the [`Class`] of the status, which says whether the request succeeded, should be
    /// retried or failed (M2-103 Table 15).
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

/// The class of a [`Code`]: Table 15 groups the codes by what the sender of
/// the inquiry does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// 200 to 299: do not retry.
    Success,
    /// 300 to 399: the inquiry should be retried.
    Redirection,
    /// 400 to 499: the inquiry failed; do not retry.
    ClientError,
    /// 500 to 599: a major error.
    ServerError,
    /// A code a Notify message uses (§12), which no Reply does (§7.4.1).
    Notify,
}

/// The chunk of a Notify message for `request_id` (M2-101 Table 39): Header Data of
/// the one property `status`, one chunk of one, no Property Data.
/// [`Notify`](tutti_midi_ci::property_exchange::Notify) carries it.
///
/// # Panics
///
/// Panics if the header does not fit a chunk. The header is a few bytes, so it always fits.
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

/// The status a chunk's Header Data gives, as a Notify message carries it, or
/// `None` when the Header Data is not a header with a status the spec lists.
#[must_use]
pub fn notify_status(chunk: &Chunk) -> Option<Code> {
    match header::Data::try_from(chunk.header_data()) {
        Ok(header::Data::Reply(reply)) => Some(reply.status),
        _ => None,
    }
}

/// How long to wait for a reply, or for the next chunk of a message: 3 seconds (M2-103 section
/// 12.2). An ACK with a Timeout Wait extends the wait (section 12.2.1).
pub const TIMEOUT: Duration = Duration::from_secs(3);

/// What a device says about a chunked transaction in an ACK or a NAK.
///
/// Every signal names the Request ID of the transaction and, in its details,
/// a chunk number; [`message`](Self::message) lays them out as M2-101 §5.10.3 has
/// the Property Exchange details (the stream id, the 14-bit chunk number, two
/// reserved bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Signal {
    /// ACK `0x10`: the sender cannot produce a reply or the next chunk in time,
    /// and asks to keep the transaction open for `wait` longer (M2-103 §12.2.1).
    TimeoutWait {
        /// The transaction.
        request_id: RequestId,
        /// The extra time.
        wait: timeout::Wait,
        /// The chunk number field, or `None` for the 0 of a transaction that has
        /// no chunk yet.
        chunk: Option<ChunkNumber>,
    },
    /// ACK `0x11`, Flow Control: chunk `chunk` is received and processed, send the
    /// next (M2-103 §15.1).
    SendNextChunks {
        /// The transaction.
        request_id: RequestId,
        /// The chunk acknowledged.
        chunk: ChunkNumber,
    },
    /// NAK `0x12`, Flow Control: send the most recent chunk again; `last_good`
    /// is the last chunk received intact, `None` for none (M2-103 §15.4).
    ResendMostRecentChunk {
        /// The transaction.
        request_id: RequestId,
        /// The last successful chunk.
        last_good: Option<ChunkNumber>,
    },
    /// NAK `0x20`: the transaction is ended and both devices consider it
    /// concluded (M2-103 §12.1).
    Terminate {
        /// The transaction.
        request_id: RequestId,
        /// The device that ends it.
        ended_by: Role,
    },
    /// NAK `0x21`: the chunks are out of sequence and cannot be recovered.
    OutOfSequence {
        /// The transaction.
        request_id: RequestId,
    },
    /// NAK `0x41`: the message is malformed.
    Malformed {
        /// The transaction.
        request_id: RequestId,
    },
    /// NAK `0x42`: a timeout has occurred (M2-103 §12.2.3).
    TimeoutHasOccurred {
        /// The transaction.
        request_id: RequestId,
    },
}

impl Signal {
    /// The Request ID of the transaction it is about.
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

    /// Builds the ACK or NAK MIDI-CI message that carries this signal, for a message of
    /// `transaction`, sent from the device that sent `header` to `destination`.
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

    /// The signal an ACK carries and the transaction it names, or `None` for an
    /// ACK that is not one of Property Exchange's.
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

    /// The signal a NAK carries and the transaction it names, or `None` for a
    /// NAK that is not one of Property Exchange's.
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
