//! The Set Profile On message as a MIDI Clip File stores it (M2-116 §6.2).

use alloc::vec::Vec;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::sysex7;

use super::Destination;
use super::id;
use crate::header::{self, DeviceId};
use crate::message::{MESSAGE_FORMAT_VERSION, Payload, encode_preamble};
use crate::read;

/// A Set Profile On message without MUIDs, as stored in a MIDI Clip File (M2-116 §6.2):
/// its Source and Destination MUIDs are both Broadcast.
///
/// This is not [`profile_configuration::SetProfileOn`](super::SetProfileOn), the message
/// sent between two MUIDs on a connection: that one holds a [`Muid`](crate::Muid) as its
/// source, which cannot be the Broadcast MUID. The [`Destination`] holds the Device ID and the
/// Number Channels Requested together as §7.8's note asks: a Group or Function Block address
/// asks for 0 Channels, so only a Channel carries a count.
///
/// ```
/// use tutti_midi_ci::profile_configuration::clip_file::SetProfileOn;
/// use tutti_midi_ci::profile_configuration::id::Id;
/// use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels};
/// use tutti_midi1::MidiChannel;
/// let on = SetProfileOn {
///     destination: Destination::Channel {
///         channel: MidiChannel::MIN,
///         channels: NumberOfChannels::new(15).unwrap(),
///     },
///     profile: Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap(),
/// };
/// assert_eq!(SetProfileOn::try_from(on.encode().payload()), Ok(on));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOn {
    /// Where the Profile is enabled, and how many Channels are requested.
    pub destination: Destination,
    /// The Profile to enable.
    pub profile: id::Id,
}

/// Why bytes are not a [`SetProfileOn`].
///
/// See M2-101 §7.8 (Set Profile On) and M2-116 §6.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The payload is not a Set Profile On message: the bytes are not `7E <device> 0D 22`
    /// and a preamble, or are too short for one.
    #[error("not a MIDI-CI Set Profile On")]
    NotSetProfileOn,
    /// The Message Format Version byte is 0 or has a reserved bit set.
    #[error("{0:#04x} is not a MIDI-CI Message Format Version")]
    Version(u8),
    /// The Device ID is a reserved value (`10` to `7D`).
    #[error("{0:#04x} is not a MIDI-CI Device ID (reserved)")]
    DeviceId(u8),
    /// The Profile Id or the Number Channels Requested is not one (a byte
    /// with its top bit set, or a manufacturer id that is not one).
    #[error("the Profile Id or Number Channels Requested of a Set Profile On is not one")]
    Body,
    /// A Group or Function Block address with a Number Channels Requested other than 0
    /// (§7.8's note).
    #[error("a Set Profile On to the Group or Function Block asks for {0} Channels, not 0")]
    ChannelsForBlock(u16),
}

impl TryFrom<sysex7::Payload<'_>> for SetProfileOn {
    type Error = Error;

    /// Reads a Set Profile On from a MIDI-CI payload. The MUIDs are not read: whatever they
    /// are, the message is a request for the Profile. A Message Format Version 1 message has
    /// no Number Channels Requested field and asks for 0.
    ///
    /// # Errors
    ///
    /// Returns a [`Error`] naming the first thing that is wrong: the payload is
    /// not a Set Profile On, its version or Device ID is invalid, its body cannot be read,
    /// or a Group or Function Block address asks for a Channel count other than 0.
    fn try_from(payload: sysex7::Payload<'_>) -> Result<Self, Error> {
        let Some((preamble, body)) = read::preamble(payload) else {
            return Err(Error::NotSetProfileOn);
        };
        if preamble.sub_id2 != super::SetProfileOn::SUB_ID_2 {
            return Err(Error::NotSetProfileOn);
        }
        MidiCiVersion::new(preamble.version).ok_or(Error::Version(preamble.version))?;
        let device_id =
            DeviceId::new(preamble.device_id).ok_or(Error::DeviceId(preamble.device_id))?;
        let (profile, channels) = read::profile_with_count_body(body).ok_or(Error::Body)?;
        let destination =
            Destination::from_wire(device_id, channels).map_err(Error::ChannelsForBlock)?;
        Ok(Self {
            destination,
            profile,
        })
    }
}

impl SetProfileOn {
    /// The CI payload, as [`message::Message::encode`](crate::message::Message::encode)
    /// gives one: Message Format Version [`MESSAGE_FORMAT_VERSION`], both MUIDs Broadcast.
    #[must_use]
    pub fn encode(self) -> Payload {
        let mut out = Vec::new();
        encode_preamble(
            self.destination.address(),
            super::SetProfileOn::SUB_ID_2,
            MESSAGE_FORMAT_VERSION,
            header::Destination::Broadcast.to_le_bytes(),
            header::Destination::Broadcast,
            &mut out,
        );
        super::encode_counted_body(
            self.destination.address(),
            MESSAGE_FORMAT_VERSION,
            self.profile,
            Some(self.destination.channels()),
            &mut out,
        );
        Payload::new(out)
    }
}
