//! The MPE Configuration Message, which sets up a zone or turns it off (M1-100 section 2.2.1).

use tutti_midi1::parameter_number::{DataEntry, Rpn};
use tutti_midi1::{MidiChannel, U7};
#[cfg(any(feature = "receiver", feature = "sender"))]
use tutti_ump::midi2::{ChannelVoice, ControlValue};

use crate::zone::{Configuration, Kind, MemberCount};

/// The message that turns an MPE zone on, with a number of Member Channels, or off.
///
/// A controller sends it so that the synthesizer uses the same channels it does. The spec calls it
/// the MPE Configuration Message (MCM).
///
/// It is sent on the zone's Manager Channel as Registered Parameter Number (RPN, a numbered
/// setting) 0/6. The value's upper byte is the number of Member Channels.
///
/// # Examples
///
/// `From` and `TryFrom` convert to and from the three things the message is made of: its channel,
/// the parameter number and the parameter's data:
///
/// ```
/// use tutti_midi1::{MidiChannel, parameter_number::{DataEntry, Rpn}};
/// use tutti_mpe::{mcm::Message, zone::{Configuration, Kind, MemberCount}};
///
/// // Turn on the Lower Zone with 7 Member Channels.
/// let message = Message::Configure(Configuration::new(Kind::Lower, MemberCount::new(7).unwrap()));
/// let (channel, rpn, data): (MidiChannel, Rpn, DataEntry) = message.into();
/// assert_eq!(channel, Kind::Lower.manager_channel());
/// assert_eq!(rpn, Rpn::MPE_CONFIGURATION_MESSAGE);
/// assert_eq!(data.msb().get(), 7);
/// assert_eq!(Message::try_from((channel, rpn, data)), Ok(message));
/// assert_eq!(message.kind(), Kind::Lower);
/// ```
///
/// # Reading it from a stream
///
/// This type does not read a stream itself. From MIDI 1.0 bytes, collect Control Change 101 and
/// 100 (the parameter number) and 6 (the data's upper byte). From MIDI 2.0 packets, take the three
/// values from a Registered Controller message. The `receiver` and `sender` modules do this for
/// you.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Turn on the zone `configuration` describes, or change it.
    Configure(Configuration),
    /// Turn off the zone of this kind: the message carried a count of `0`.
    Deactivate(Kind),
}

/// Why a channel, parameter and data are not an MPE Configuration Message.
///
/// The spec has a receiver ignore such a message (M1-100 section 2.2.1: "All other values are
/// invalid and should be ignored").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The parameter is not the MPE Configuration parameter (RPN 0/6).
    #[error("the Registered Parameter is {0:?}, not the MPE Configuration RPN 0/6")]
    NotMpeConfigurationRpn(Rpn),
    /// The message was sent on a channel that is not a Manager Channel (channel 1 or 16).
    #[error("an MPE Configuration Message goes on Channel 1 or 16, not on {0:?}")]
    NotManagerChannel(MidiChannel),
    /// The member count is more than 15.
    #[error("a zone has at most 15 Member Channels, not {0:?}")]
    TooManyMemberChannels(U7),
}

impl TryFrom<(MidiChannel, Rpn, DataEntry)> for Message {
    type Error = Error;

    /// Reads the message from its channel, parameter and data.
    ///
    /// A count of `0` is [`Message::Deactivate`]. The count is the data's upper byte; the lower
    /// byte "has no function" and is not read.
    ///
    /// # Errors
    ///
    /// - [`Error::NotMpeConfigurationRpn`] if the parameter is not RPN 0/6.
    /// - [`Error::NotManagerChannel`] if the channel is not the spec's Channel 1 or 16.
    /// - [`Error::TooManyMemberChannels`] if the count is over 15.
    ///
    /// They are checked in that order.
    ///
    /// # Examples
    ///
    /// A count of 0 on Channel 16 turns the Upper Zone off, and a count of 16 is refused:
    ///
    /// ```
    /// use tutti_midi1::parameter_number::{DataEntry, Rpn};
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_mpe::mcm::{Error, Message};
    /// use tutti_mpe::zone::Kind;
    ///
    /// let channel = MidiChannel::new(15).unwrap(); // the spec's Channel 16
    /// let rpn = Rpn::MPE_CONFIGURATION_MESSAGE;
    ///
    /// let off = DataEntry::new(U7::MIN, U7::MIN);
    /// assert_eq!(Message::try_from((channel, rpn, off)), Ok(Message::Deactivate(Kind::Upper)));
    ///
    /// let count = U7::new(16).unwrap();
    /// let too_many = DataEntry::new(count, U7::MIN);
    /// assert_eq!(
    ///     Message::try_from((channel, rpn, too_many)),
    ///     Err(Error::TooManyMemberChannels(count))
    /// );
    /// ```
    fn try_from((channel, parameter, data): (MidiChannel, Rpn, DataEntry)) -> Result<Self, Error> {
        if parameter != Rpn::MPE_CONFIGURATION_MESSAGE {
            return Err(Error::NotMpeConfigurationRpn(parameter));
        }
        let kind = [Kind::Lower, Kind::Upper]
            .into_iter()
            .find(|kind| kind.manager_channel() == channel)
            .ok_or(Error::NotManagerChannel(channel))?;
        let count = data.msb();
        if count == U7::MIN {
            return Ok(Self::Deactivate(kind));
        }
        MemberCount::new(count.get())
            .map(|member_count| Self::Configure(Configuration::new(kind, member_count)))
            .ok_or(Error::TooManyMemberChannels(count))
    }
}

#[cfg(any(feature = "receiver", feature = "sender"))]
impl Message {
    /// Returns the channel to send on and the message as a MIDI 2.0 Registered Controller.
    ///
    /// Only with the `receiver` or `sender` feature.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_mpe::mcm::Message;
    /// use tutti_mpe::zone::Kind;
    ///
    /// let (channel, _voice) = Message::Deactivate(Kind::Upper).to_channel_voice();
    /// assert_eq!(channel, Kind::Upper.manager_channel());
    /// ```
    #[must_use]
    pub fn to_channel_voice(self) -> (MidiChannel, ChannelVoice) {
        let (channel, controller, data) = self.into();
        let value = ControlValue::from(data);
        (
            channel,
            ChannelVoice::RegisteredController { controller, value },
        )
    }
}

impl From<Message> for (MidiChannel, Rpn, DataEntry) {
    /// The channel, parameter and data that carry the message.
    ///
    /// The channel is the zone's Manager Channel, which is how a receiver knows which zone is
    /// meant. The count is in the data's upper byte, `0` for [`Message::Deactivate`].
    fn from(mcm: Message) -> Self {
        let count = match mcm {
            Message::Configure(configuration) => U7::from(configuration.member_count()),
            Message::Deactivate(_) => U7::MIN,
        };
        (
            mcm.kind().manager_channel(),
            Rpn::MPE_CONFIGURATION_MESSAGE,
            DataEntry::new(count, U7::MIN),
        )
    }
}

impl Message {
    /// Returns which zone the message is about (M1-100 section 2.2.1).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn kind(self) -> Kind {
        match self {
            Self::Configure(configuration) => configuration.kind(),
            Self::Deactivate(kind) => kind,
        }
    }
}

#[cfg(test)]
mod tests;
