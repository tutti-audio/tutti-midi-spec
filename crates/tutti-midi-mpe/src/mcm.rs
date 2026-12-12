//! The MPE Configuration Message that declares a zone (M1-100 section 2.2.1, RPN 6).

use tutti_ump::{Address, Message, MidiChannel, MidiGroup, RegisteredData, Rpn, U7, Ump, Voice2};

use crate::{MemberCount, MpeZone};

/// An MPE Configuration Message (M1-100 section 2.2.1): the Registered Parameter Number 0/6 sent
/// on a zone's Manager Channel, whose data MSB is the zone's Number of Member Channels. It is the
/// MIDI 2.0 Registered Controller [`Rpn::MPE_CONFIGURATION`] in a UMP; a MIDI 1.0 stream of it
/// (CC 101, CC 100, CC 6) reaches this form through `tutti_ump::midi1::Midi2Translator`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mcm {
    /// Configure `zone` with `members` Member Channels.
    Configure {
        /// The zone the message addresses, by its Manager Channel.
        zone: MpeZone,
        /// The zone's new member count.
        members: MemberCount,
    },
    /// Disable `zone`: the message carried a count of `0`.
    Disable {
        /// The zone the message addresses, by its Manager Channel.
        zone: MpeZone,
    },
}

/// A packet that is no MPE Configuration Message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum McmError {
    /// The packet is not a MIDI 2.0 Registered Controller.
    #[error("the packet is not a Registered Controller")]
    NotRegisteredController,
    /// The Registered Controller is another parameter than RPN 0/6.
    #[error("the Registered Controller is {0:?}, not the MPE Configuration RPN 0/6")]
    NotConfiguration(Rpn),
    /// The message is on a channel that is neither zone's Manager Channel: "All other values are
    /// invalid and should be ignored".
    #[error("an MPE Configuration Message goes on Channel 1 or 16, not on {0:?}")]
    NotManagerChannel(MidiChannel),
    /// The member count is more than 15. It is refused, not clamped, so a receiver keeps the zone
    /// it had.
    #[error("a zone has at most 15 Member Channels, not {0:?}")]
    TooManyMembers(U7),
}

impl TryFrom<&Ump> for Mcm {
    type Error = McmError;

    /// Decodes an MCM into the zone it addresses and what it asks. A count of `0` is the spec's
    /// disable-this-zone value, an [`Mcm::Disable`]; the count is the data's MSB and the rest of the
    /// data is ignored (M2-104 section 7.4.7.1).
    ///
    /// # Errors
    ///
    /// [`McmError`] names why `ump` is no MCM.
    fn try_from(ump: &Ump) -> Result<Self, McmError> {
        let Ok(Message::Midi2(address, Voice2::Registered { controller, value })) = ump.decode()
        else {
            return Err(McmError::NotRegisteredController);
        };
        if controller != Rpn::MPE_CONFIGURATION {
            return Err(McmError::NotConfiguration(controller));
        }
        let zone = [MpeZone::Lower, MpeZone::Upper]
            .into_iter()
            .find(|zone| zone.manager_channel() == address.channel)
            .ok_or(McmError::NotManagerChannel(address.channel))?;
        let count = value.to_u7();
        if count == U7::MIN {
            return Ok(Self::Disable { zone });
        }
        MemberCount::new(count.get())
            .map(|members| Self::Configure { zone, members })
            .ok_or(McmError::TooManyMembers(count))
    }
}

/// What a sender knows of a receiver's zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    /// Nothing: the zone is told what it is.
    Unknown,
    /// The zone is off.
    Off,
    /// The zone has these Member Channels.
    Members(MemberCount),
}

impl Mcm {
    /// The zone the message addresses.
    #[must_use]
    pub const fn zone(self) -> MpeZone {
        match self {
            Self::Configure { zone, .. } | Self::Disable { zone } => zone,
        }
    }

    /// The message that takes a receiver whose `zone` is `known` to `want` Member Channels
    /// (`None`: off), if there is one.
    pub(crate) fn between(zone: MpeZone, known: Known, want: Option<MemberCount>) -> Option<Self> {
        match want {
            Some(members) if known != Known::Members(members) => {
                Some(Self::Configure { zone, members })
            }
            None if known != Known::Off => Some(Self::Disable { zone }),
            _ => None,
        }
    }

    /// Whether the message turns a zone on, as against off.
    pub(crate) const fn is_configure(self) -> bool {
        matches!(self, Self::Configure { .. })
    }

    /// The message as a MIDI 2.0 Registered Controller in `group`, address
    /// [`Rpn::MPE_CONFIGURATION`], on the addressed zone's Manager Channel (which is how a receiver
    /// knows the zone): the data is the member count, `0` for [`Disable`](Self::Disable), in the
    /// top 7 bits of the 32-bit field (M2-104 section 7.4.7.1), so it round-trips with
    /// [`Mcm::try_from`].
    #[must_use]
    pub fn to_ump(self, group: MidiGroup) -> Ump {
        let members = match self {
            Self::Configure { members, .. } => U7::from(members),
            Self::Disable { .. } => U7::MIN,
        };
        Message::Midi2(
            Address {
                group,
                channel: self.zone().manager_channel(),
            },
            Voice2::Registered {
                controller: Rpn::MPE_CONFIGURATION,
                value: RegisteredData::new(members, U7::MIN).into(),
            },
        )
        .into()
    }
}

#[cfg(test)]
mod tests;
