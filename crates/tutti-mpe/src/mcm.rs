//! The MPE Configuration Message that declares a zone (M1-100 section 2.2.1, RPN 6).

use tutti_midi1::parameter_number::{DataEntry, Rpn};
use tutti_midi1::{MidiChannel, U7};
#[cfg(any(feature = "receiver", feature = "sender"))]
use tutti_ump::midi2::{ChannelVoice, ControlValue};

use crate::zone::{Configuration, Kind, MemberCount};

/// The MPE Configuration Message (MCM): a message sent on a zone's Manager Channel that turns the zone
/// on, with a number of Member Channels, or off (M1-100 section 2.2.1).
///
/// It is sent as Registered Parameter Number 0/6, whose data MSB is the zone's number of Member
/// Channels. Convert with `TryFrom` and `From` to and from the triple
/// `(MidiChannel, Rpn, DataEntry)`: the channel it is sent on, the parameter and its data. Collect the triple from the Control Change
/// messages 101, 100 and 6 of a MIDI 1.0 stream, or from a UMP Registered Controller message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Activate the zone `configuration` describes, or reconfigure it ("MPE Zone is configured").
    Configure(Configuration),
    /// Deactivate the zone of this kind: the message carried a count of `0`.
    Deactivate(Kind),
}

/// A triple that is no MPE Configuration Message (M1-100 section 2.2.1: "All other values are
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

    /// Decodes an MCM into the zone it addresses and what it asks. A count of `0` is the spec's
    /// deactivate-this-zone value, a [`Message::Deactivate`]; the count is the data's MSB and the LSB
    /// "has no function".
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::parameter_number::{DataEntry, Rpn};
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_mpe::mcm::Message;
    /// use tutti_mpe::zone::Kind;
    ///
    /// // Count 0 on channel 16 deactivates the Upper Zone.
    /// let data = DataEntry::new(U7::MIN, U7::MIN);
    /// let channel = MidiChannel::new(15).unwrap();
    /// assert_eq!(
    ///     Message::try_from((channel, Rpn::MPE_CONFIGURATION_MESSAGE, data)),
    ///     Ok(Message::Deactivate(Kind::Upper))
    /// );
    /// ```
    ///
    /// # Errors
    ///
    /// [`Error`] names why the triple is no MCM.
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
    /// Returns the message as a MIDI 2.0 Registered Controller, with the channel it goes on.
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
    /// The message as the channel it goes on (the addressed zone's Manager Channel, which is how a
    /// receiver knows the zone), [`Rpn::MPE_CONFIGURATION_MESSAGE`] and the member count in the data MSB, `0`
    /// for [`Message::Deactivate`], so it round-trips with [`Message::try_from`].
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
    /// The kind of zone the message addresses: the Lower Zone for Manager Channel 1, the Upper Zone
    /// for Manager Channel 16 (M1-100 section 2.2.1).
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
