//! What reading bytes can give: a message, or why it was not one.

use super::{MESSAGE_FORMAT_VERSION, Message};
use crate::header::{Destination, DeviceId, Header, Muid};
use crate::management::{self, StatusDetails, StatusMessage};
use crate::nak;
use crate::profile_configuration::id;
use tutti_midi1::U7;

/// What [`Message::decode`] made of some bytes.
///
/// See M2-101 §5.3 (Message Format) and §5.11 (NAK).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub enum Decoded {
    /// A message.
    Message(Message),
    /// A MIDI-CI message that could not be read.
    NotUnderstood(NotUnderstood),
    /// Not a MIDI-CI message (no `7E <id> 0D`), or shorter than the 13-byte header.
    NotCi,
}

/// A MIDI-CI message that could not be read, with whatever its header said, so you can refuse it
/// (M2-101 §5.3, §5.11).
///
/// The fields are raw bytes, because one of them may be the problem.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::message::{Decoded, Message, Reason};
/// use tutti_ump::sysex7::Payload;
///
/// // A MIDI-CI message with a sub-ID#2 of `0x60`, which means nothing.
/// let mut bytes = vec![0x7E, 0x7F, 0x0D, 0x60, 0x02];
/// bytes.extend([0x42, 0, 0, 0]); // from MUID 0x42
/// bytes.extend([0x7F, 0x7F, 0x7F, 0x7F]); // to everybody
/// let decoded = Message::decode(Payload::try_from(&bytes[..]).unwrap());
/// let Decoded::NotUnderstood(unread) = decoded else { panic!() };
/// assert_eq!(unread.reason, Reason::MessageNotSupported);
/// assert!(unread.nak(Muid::new(0x43).unwrap()).is_some());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NotUnderstood {
    /// The Device ID byte as sent.
    pub device_id: u8,
    /// The sub-ID#2 byte as sent: the kind of message.
    pub sub_id2: U7,
    /// The version byte as sent.
    pub message_format_version: u8,
    /// The sender, or `None` if the bytes are not an address a device can own.
    pub source: Option<Muid>,
    /// Who it was for, or `None` if the bytes are not a valid address.
    pub destination: Option<Destination>,
    /// Why it could not be read.
    pub reason: Reason,
}

/// Why a MIDI-CI message was not read ([`NotUnderstood::reason`]).
///
/// See M2-101 §5.3, §5.4 (Message Format Version) and Table 16 (NAK Status Codes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// A reserved bit (7 to 5) of the version is set (§5.3).
    ReservedVersionBits,
    /// Version `0x00`, which is no longer used (§5.4).
    DeprecatedVersion,
    /// The Device ID is in the reserved range `0x10..=0x7D` (Table 5).
    ReservedDeviceId,
    /// The sender's MUID is one no device can own (§3.3).
    InvalidSourceMuid,
    /// The destination MUID is reserved (§3.3).
    InvalidDestinationMuid,
    /// A kind of message this crate does not know.
    MessageNotSupported,
    /// An Endpoint question or answer with a reserved Status (`0x01..=0x7F`, Table 10).
    ReservedStatus,
    /// The message went to the wrong kind of address (§3.3.3): a broadcast one sent to one device, or
    /// the reverse.
    WrongDestination,
    /// The body is broken: too short, a byte of 128 or more, or a field out of range.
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
    /// Returns the refusal to send back from your address `own`.
    ///
    /// Returns `None` if the sender is unknown, or if the message is itself an ACK or a NAK. Without
    /// that rule two devices could refuse each other forever. The spec does not say so.
    ///
    /// The NAK goes to the sender on the Device ID it used, or the Function Block if that was
    /// reserved. It is written in [`MESSAGE_FORMAT_VERSION`] (M2-101 §5.4). Its status follows
    /// [`reason`](Self::reason), and it names the sub-ID#2 that failed. See the
    /// [type page](NotUnderstood) for an example.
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
