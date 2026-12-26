//! The body that "yes" (ACK) and "no" (NAK) messages share (M2-101 §5.10 and §5.11, Tables 13 to
//! 16): which message is answered, a status code, five bytes of detail and a text.

use alloc::vec::Vec;
use tutti_midi1::{U7, U14};

use super::MessageText;
use crate::profile_configuration::id;
use crate::property_exchange::{ChunkNumber, RequestId};

pub(crate) mod sealed {
    pub trait Sealed {}
}

/// The kind of status a [`StatusMessage`] carries: [`crate::ack::Status`] for "yes" or
/// [`crate::nak::Status`] for "no".
///
/// Sealed: only those two implement it.
pub trait StatusCode: sealed::Sealed + Copy + Default {
    /// `"Ack"` or `"Nak"`, used in error text.
    const NAME: &'static str;

    /// Returns the status a code byte and a data byte stand for.
    fn from_wire(code: U7, data: U7) -> Self;

    /// Returns the status code byte.
    fn code(self) -> U7;

    /// Returns the status data byte.
    fn data(self) -> U7;
}

/// The body of an ACK or a NAK (M2-101 §5.10 and §5.11, Tables 13 to 16).
///
/// The two are laid out the same and differ only in their codes. A NAK from an older device
/// (Message Format Version 1) has nothing past its first byte: the missing fields read as zero or
/// empty.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::management::{MessageText, StatusDetails, StatusMessage};
/// use tutti_midi_ci::nak;
/// use tutti_midi1::U7;
///
/// let refusal = StatusMessage::new(U7::new(0x34).unwrap(), nak::Status::NotInUse)
///     .message_text(MessageText::new("no such channel").unwrap())
///     .details(StatusDetails::default());
/// assert_eq!(refusal.status, nak::Status::NotInUse);
/// assert_eq!(refusal.message_text.as_str(), "no such channel");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StatusMessage<S: StatusCode> {
    /// The sub-ID#2 of the message being answered (§5.10.1, §5.11.1). 0 in a NAK if unknown.
    pub original_transaction_sub_id2: U7,
    /// Why.
    pub status: S,
    /// Extra bytes whose meaning depends on the message answered. Zero if none.
    pub details: StatusDetails,
    /// A reason for a person to read.
    pub message_text: MessageText,
}

/// The five detail bytes of an ACK or NAK (M2-101 §5.10.3, §5.11.3).
///
/// What they mean depends on the message answered: a Profile message puts the Profile Id there, and
/// a Property Exchange message its Request ID and Chunk number (M2-103 §12). They are kept
/// exactly as received.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::management::StatusDetails;
/// use tutti_midi_ci::property_exchange::{ChunkNumber, RequestId};
///
/// let id = RequestId::new(3).unwrap();
/// let details = StatusDetails::property_exchange(id, Some(ChunkNumber::FIRST));
/// assert_eq!(details.as_property_exchange(), Some((id, Some(ChunkNumber::FIRST))));
/// assert_eq!(StatusDetails::default().get().map(|b| b.get()), [0; 5]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StatusDetails([U7; 5]);

impl Default for StatusDetails {
    /// Five zero bytes: what an absent Details field reads as (NAK, §5.11.1).
    fn default() -> Self {
        Self([U7::MIN; 5])
    }
}

impl StatusDetails {
    /// Creates details naming `profile`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::management::StatusDetails;
    /// use tutti_midi_ci::profile_configuration::id::Id;
    ///
    /// let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// assert_eq!(StatusDetails::profile(id).get()[0].get(), 0x7E);
    /// ```
    #[must_use]
    pub fn profile(profile: id::Id) -> Self {
        Self(profile.to_bytes().map(U7::masked))
    }

    /// Creates the details of a Property Exchange message: its Request ID and the Chunk number (none
    /// is 0).
    ///
    /// See the [`StatusDetails`] example.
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

    /// Returns the five bytes as sent.
    ///
    /// See the [`StatusDetails`] example.
    #[must_use]
    pub const fn get(self) -> [U7; 5] {
        self.0
    }

    /// Returns the Request ID and Chunk number, or `None` if the bytes do not hold them.
    ///
    /// See the [`StatusDetails`] example.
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
    /// Creates a message answering `sub_id2` with `status`, with no details or text.
    ///
    /// See the [`StatusMessage`] example.
    #[must_use]
    pub fn new(sub_id2: U7, status: S) -> Self {
        Self {
            original_transaction_sub_id2: sub_id2,
            status,
            details: StatusDetails::default(),
            message_text: MessageText::default(),
        }
    }

    /// Returns this message with the five detail bytes set.
    ///
    /// See the [`StatusMessage`] example.
    #[must_use]
    pub fn details(mut self, details: StatusDetails) -> Self {
        self.details = details;
        self
    }

    /// Returns this message with a text.
    ///
    /// See the [`StatusMessage`] example.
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
