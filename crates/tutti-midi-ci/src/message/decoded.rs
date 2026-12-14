//! What decoding a payload gives: a message, or an NotUnderstood the NAK can be addressed from.

use super::{MESSAGE_FORMAT_VERSION, Message};
use crate::header::{Destination, DeviceId, Header, Muid};
use crate::management::{self, StatusDetails, StatusMessage};
use crate::nak;
use crate::profile_configuration::id;
use tutti_midi1::U7;

/// What [`Message::decode`] made of a payload.
///
/// See M2-101 §5.3 (Message Format) and §5.11 (NAK).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub enum Decoded {
    /// A message this codec models.
    Message(Message),
    /// A MIDI-CI message that could not be read, with what its header said.
    NotUnderstood(NotUnderstood),
    /// Not a MIDI-CI message (not `7E <id> 0D`), or too short to hold the 13-byte
    /// preamble.
    NotCi,
}

/// A MIDI-CI message that could not be read. It keeps the fields of the header that
/// were there, so you can answer with a NAK (M2-101 §5.3, §5.11).
///
/// A message is unread when its sub-ID#2 is not one this crate models, its version or
/// format is not supported, its Message Format Version has reserved bits set, or it
/// is malformed.
///
/// The fields are the raw bytes, because the reason may be that one of them was
/// not valid: the Device ID may be reserved, the version may be 0, the source may
/// be a MUID nobody can own (`None`, and then there is nobody to answer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NotUnderstood {
    /// The Device ID byte as sent.
    pub device_id: u8,
    /// The sub-ID#2 byte as sent.
    pub sub_id2: U7,
    /// The Message Format Version byte as sent.
    pub message_format_version: u8,
    /// The sender's MUID, or `None` when the four bytes are not one a device can
    /// own.
    pub source: Option<Muid>,
    /// The Destination MUID, or `None` when it is not a MUID or the Broadcast
    /// MUID.
    pub destination: Option<Destination>,
    /// Why it was not read.
    pub reason: Reason,
}

/// Why a MIDI-CI message was not read ([`NotUnderstood::reason`]).
///
/// See M2-101 §5.3, §5.4 (Message Format Version) and Table 16 (NAK Status Codes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// A reserved bit (7 to 5) of the Message Format Version is set (§5.3).
    ReservedVersionBits,
    /// Message Format Version `0x00`, which is deprecated (§5.4).
    DeprecatedVersion,
    /// The Device ID is in the reserved range `0x10..=0x7D` (Table 5).
    ReservedDeviceId,
    /// The source MUID is reserved or the Broadcast MUID: a device cannot own
    /// either (§3.3).
    InvalidSourceMuid,
    /// The destination MUID is reserved (§3.3).
    InvalidDestinationMuid,
    /// A sub-ID#2 this codec does not model.
    MessageNotSupported,
    /// An Inquiry: Endpoint or its reply with a Status that is reserved
    /// (`0x01..=0x7F`, Table 10): the Device cannot give that information.
    ReservedStatus,
    /// A message of a kind it models, sent to the wrong kind of destination
    /// (§3.3.3): Discovery, Invalidate MUID or a Profile report to one device, or a
    /// reply, an Endpoint message, a Profile inquiry or Set, ACK or NAK to the
    /// Broadcast MUID.
    WrongDestination,
    /// The body is malformed: too short, a byte with its top bit set, or a field
    /// out of range (a Receivable Maximum SysEx Message Size under 128, a
    /// Function Block that is not 0 to 31 or `0x7F`, a text that runs past the
    /// message).
    Malformed,
}

impl Reason {
    /// The NAK status Table 16 gives this: `0x02` (version not
    /// supported) for a version the Device cannot read (§5.3 names reserved
    /// bits; version 0 is this crate's reading), `0x01` (message not
    /// supported), else `0x41` (message malformed).
    #[must_use]
    pub(crate) fn nak_status(self) -> nak::Status {
        match self {
            Self::ReservedVersionBits | Self::DeprecatedVersion => nak::Status::VersionNotSupported,
            Self::MessageNotSupported => nak::Status::MessageNotSupported,
            // §5.8: a device that cannot provide the information for the given
            // Status replies with a NAK: the generic one, which is not retried.
            Self::ReservedStatus => nak::Status::Nak,
            _ => nak::Status::Malformed,
        }
    }
}

impl NotUnderstood {
    /// Returns the NAK that answers this message from the device `own`, or `None` if
    /// the sender is unknown (its source was not a valid MUID) or the message is itself
    /// an ACK or NAK.
    ///
    /// The NAK goes to the sender on the Device ID it used (the Function Block when that
    /// was reserved), in this crate's [`MESSAGE_FORMAT_VERSION`] (M2-101 §5.4). Its Status Code
    /// follows [`reason`](Self::reason) and its Original Transaction is the sub-ID#2
    /// that failed.
    ///
    /// This crate never NAKs an ACK or a NAK, so two devices cannot answer each other
    /// forever. The spec does not say so; it is this crate's rule.
    #[must_use]
    pub fn nak(&self, own: Muid) -> Option<Message> {
        if matches!(
            self.sub_id2,
            management::Ack::SUB_ID_2 | management::Nak::SUB_ID_2
        ) {
            return None;
        }
        Some(Message::Management(management::Message::Nak(
            management::Nak {
                header: Header {
                    device_id: DeviceId::new(self.device_id).unwrap_or(DeviceId::FunctionBlock),
                    message_format_version: MESSAGE_FORMAT_VERSION,
                    source: own,
                },
                destination: self.source?,
                nak: StatusMessage::new(self.sub_id2, self.reason.nak_status()),
            },
        )))
    }
}

/// The one NAK builder (M2-101 §5.11): from the device of `from`, to `destination`, of the
/// message with Sub-ID#2 `original`; `profile` fills the five detail bytes
/// (§5.11.3) of a NAK about a Profile.
pub(crate) fn nak_message(
    from: Header,
    destination: Muid,
    original: U7,
    status: nak::Status,
    profile: Option<id::Id>,
) -> Message {
    let nak = StatusMessage::new(original, status);
    Message::Management(management::Message::Nak(management::Nak {
        header: from,
        destination,
        nak: match profile {
            Some(profile) => nak.details(StatusDetails::profile(profile)),
            None => nak,
        },
    }))
}
