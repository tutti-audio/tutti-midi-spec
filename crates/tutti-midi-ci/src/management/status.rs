//! ACK and NAK (M2-101 §5.10 and §5.11, Tables 13 to 16): the two share one
//! body, an original sub-ID#2, a status code and data, five bytes of detail and
//! a text.

use alloc::vec::Vec;
use tutti_midi1::{U7, U14};

use super::MessageText;
use crate::profile_configuration::id;
use crate::property_exchange::{ChunkNumber, RequestId};

pub(crate) mod sealed {
    pub trait Sealed {}
}

/// The status of a [`StatusMessage`]: [`crate::ack::Status`] for an ACK (Table 14), or
/// [`crate::nak::Status`] for a NAK (Table 16).
///
/// This trait is sealed: only those two types implement it.
pub trait StatusCode: sealed::Sealed + Copy + Default {
    /// The name of the message, `"Ack"` or `"Nak"`, used in error text.
    const NAME: &'static str;

    /// Returns the status that a status code and status data from the wire stand for.
    fn from_wire(code: U7, data: U7) -> Self;

    /// Returns the status code byte.
    fn code(self) -> U7;

    /// Returns the status data byte.
    fn data(self) -> U7;
}

/// An ACK or a NAK (M2-101 §5.10 and §5.11, Tables 13 to 16): the spec lays the
/// two bodies out field for field alike, and what differs is the codes and the
/// sub-ID#2. [`StatusMessage<ack::Status>`] is the positive answer or the notice
/// of an activity under way, such as a Timeout Wait, and its message is defined
/// for mechanisms published elsewhere, whose own specifications explain its use.
/// [`StatusMessage<nak::Status>`] is the answer to a message a device does not
/// understand: everything past its first byte was added in Message Format
/// Version 2, an older device sent an empty NAK, and each absent field reads as
/// zero or empty.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StatusMessage<S: StatusCode> {
    /// `Original Transaction Sub-ID#2 Classification`: the sub-ID#2 of the
    /// message this answers (ACK, §5.10.1), or of the message being NAK'd, 0 if
    /// unknown, which with the other fields links the NAK to the original
    /// Transaction (NAK, §5.11.1).
    pub original_transaction_sub_id2: U7,
    /// The status code and its data: why.
    pub status: S,
    /// The details for each Sub ID Classification: zero when a transaction has no
    /// detail to add.
    pub details: StatusDetails,
    /// The human-readable reason (Message Length and Message Text).
    pub message_text: MessageText,
}

/// The five Details bytes of an ACK or a NAK (M2-101 §5.10.3, §5.11.3): their
/// meaning depends on the original sub-ID#2. A Profile message has the Profile Id;
/// a Property Exchange message has its Request ID and Chunk number (M2-103 §12);
/// Process Inquiry's are reserved. The five bytes are kept exactly as received, so a
/// decoded message encodes back to the same bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StatusDetails([U7; 5]);

impl Default for StatusDetails {
    /// Five zero bytes: what an absent Details field reads as (NAK, §5.11.1).
    fn default() -> Self {
        Self([U7::MIN; 5])
    }
}

impl StatusDetails {
    /// Creates Details that name `profile`.
    #[must_use]
    pub fn profile(profile: id::Id) -> Self {
        Self(profile.to_bytes().map(U7::masked))
    }

    /// The Details of a Property Exchange transaction: its Request ID, the 14-bit
    /// number of the Chunk the message is about (0 for none), and two reserved bytes.
    #[must_use]
    pub fn property_exchange(request_id: RequestId, chunk: Option<ChunkNumber>) -> Self {
        let chunk = chunk.map_or(U14::MIN, U14::from);
        Self([
            U7::from(request_id),
            chunk.lsb(),
            chunk.msb(),
            U7::MIN,
            U7::MIN,
        ])
    }

    /// Returns the five bytes as they go on the wire.
    #[must_use]
    pub const fn get(self) -> [U7; 5] {
        self.0
    }

    /// Returns the Request ID and Chunk number of a Property Exchange transaction, or
    /// `None` if the first byte is not a Request ID or the Chunk number is not a 14-bit
    /// value.
    #[must_use]
    pub fn as_property_exchange(self) -> Option<(RequestId, Option<ChunkNumber>)> {
        let [request_id, lsb, msb, ..] = self.0;
        let request_id = RequestId::new(request_id.get())?;
        let chunk = U14::from_le_bytes([lsb.get(), msb.get()])?;
        Some((request_id, ChunkNumber::new(chunk.get())))
    }

    /// Whether the Details name `profile` or are zeroes, which a peer with nothing to
    /// name sends.
    pub(crate) fn names_profile(self, profile: id::Id) -> bool {
        let bytes = self.0.map(U7::get);
        bytes == profile.to_bytes() || bytes == [0; 5]
    }
}

impl From<[U7; 5]> for StatusDetails {
    fn from(bytes: [U7; 5]) -> Self {
        Self(bytes)
    }
}

impl<S: StatusCode> ::core::fmt::Display for StatusMessage<S> {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        write!(
            f,
            "{} with status {:#04x}",
            S::NAME,
            self.status.code().get()
        )
    }
}

impl<S: StatusCode> StatusMessage<S> {
    /// A message for the original sub-ID#2 `sub_id2` with a status,
    /// no details and no text.
    #[must_use]
    pub fn new(sub_id2: U7, status: S) -> Self {
        Self {
            original_transaction_sub_id2: sub_id2,
            status,
            details: StatusDetails::default(),
            message_text: MessageText::default(),
        }
    }

    /// With the 5-byte detail block.
    #[must_use]
    pub fn details(mut self, details: StatusDetails) -> Self {
        self.details = details;
        self
    }

    /// With a text.
    #[must_use]
    pub fn message_text(mut self, message: MessageText) -> Self {
        self.message_text = message;
        self
    }

    /// Whether the details name `profile` (§5.10.3, §5.11.3) or are zeroes.
    pub(crate) fn names_profile(&self, profile: id::Id) -> bool {
        self.details.names_profile(profile)
    }

    /// The body of Table 13 or Table 15.
    pub(crate) fn encode_body(&self, out: &mut impl Extend<u8>) {
        out.extend([
            self.original_transaction_sub_id2.get(),
            self.status.code().get(),
            self.status.data().get(),
        ]);
        out.extend(self.details.get().map(U7::get));
        let mut text = Vec::new();
        self.message_text.encode(&mut text);
        // The length is a 14-bit field; the text of a message we hold
        // is at most 103 bytes, and one read from a peer fits it.
        let len = U14::from_len(text.len()).unwrap_or(U14::MAX);
        out.extend(len.to_le_bytes());
        out.extend(text.into_iter().take(usize::from(len.get())));
    }

    /// Reads the body, or `None` when it is malformed: a byte with its
    /// top bit set, or a Message Length that runs past the message.
    ///
    /// A body that stops before a field defaults it, as §5.3 has a receiver
    /// read only the fields of the received version.
    pub(crate) fn decode_body(b: &[u8]) -> Option<Self> {
        let status = crate::read::status_body(b)?;
        Some(Self {
            original_transaction_sub_id2: status.sub_id2,
            status: S::from_wire(status.status_code, status.status_data),
            details: StatusDetails(status.details),
            message_text: status.message,
        })
    }
}

#[cfg(test)]
mod tests;
