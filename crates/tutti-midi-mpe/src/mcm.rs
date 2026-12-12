//! The MPE Configuration Message that declares a zone (M1-100 section 2.2.1, RPN 6).

use tutti_ump::{Address, Message, MidiGroup, RegisteredData, Rpn, U7, Ump, Voice2};

use crate::{MemberCount, MpeZone};

/// An MPE Configuration Message (RP-053, M2-104 section 7.4.7) read off the
/// wire: the zone it addresses, and either its Number of Member Channels or the
/// value `0` that disables the zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mcm {
    /// Configure `zone` with `members` Member Channels.
    Configure {
        /// The zone the message addresses, by its manager channel.
        zone: MpeZone,
        /// The zone's new member count.
        members: MemberCount,
    },
    /// Disable `zone`: the message carried a count of `0`.
    Disable {
        /// The zone the message addresses, by its manager channel.
        zone: MpeZone,
    },
}

/// The packet is no MPE Configuration Message the crate accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the packet is no MPE Configuration Message on a zone's manager channel")]
pub struct McmError;

impl TryFrom<&Ump> for Mcm {
    type Error = McmError;

    /// Decodes an MCM into the zone it addresses and what it asks, if `ump` is
    /// an MPE Configuration Message (RPN bank `0x00`, index `0x06`) on a zone's
    /// manager channel; [`McmError`] for any other message.
    ///
    /// A count of `0` is the spec's disable-this-zone value, an
    /// [`Mcm::Disable`]. A message is rejected, not clamped, when RP-053 does
    /// not allow it: an MCM goes on Ch1 or Ch16 only, and a zone has at most
    /// 15 members. Clamping would silently reconfigure the zone to something
    /// the sender never asked for; the error lets the caller keep the zone it
    /// had.
    fn try_from(ump: &Ump) -> Result<Self, McmError> {
        let Ok(Message::Midi2(address, Voice2::Registered { controller, value })) = ump.decode()
        else {
            return Err(McmError);
        };
        if controller != Rpn::MPE_CONFIGURATION {
            return Err(McmError);
        }
        let zone = [MpeZone::Lower, MpeZone::Upper]
            .into_iter()
            .find(|z| z.manager_channel() == address.channel)
            .ok_or(McmError)?;
        // The member count is the top 7 bits of the 32-bit data.
        match value.to_u7().get() {
            0 => Ok(Self::Disable { zone }),
            count => MemberCount::new(count)
                .map(|members| Self::Configure { zone, members })
                .ok_or(McmError),
        }
    }
}

impl Mcm {
    /// The zone the message addresses and its member count: `0` disables it.
    fn zone_and_count(self) -> (MpeZone, u8) {
        match self {
            Self::Configure { zone, members } => (zone, members.get()),
            Self::Disable { zone } => (zone, 0),
        }
    }

    /// The message that takes a receiver whose `zone` has `had` Member Channels
    /// (`Some(None)`: no zone; `None`: not known) to `want`, if there is one: a
    /// zone of unknown configuration is always told what it is.
    pub(crate) fn between(
        zone: MpeZone,
        had: Option<Option<MemberCount>>,
        want: Option<MemberCount>,
    ) -> Option<Self> {
        match (had, want) {
            (had, Some(members)) if had != Some(Some(members)) => {
                Some(Self::Configure { zone, members })
            }
            (had, None) if had != Some(None) => Some(Self::Disable { zone }),
            _ => None,
        }
    }

    /// The message as a MIDI 2.0 Registered Controller (RPN), address
    /// [`Rpn::MPE_CONFIGURATION`], on the addressed zone's *manager* channel
    /// (Ch1 lower / Ch16 upper, which is how a receiver knows the zone) in
    /// `group`: the data is the member count, `0` for [`Disable`](Self::Disable).
    ///
    /// The 7-bit member count sits in the top 7 bits of the 32-bit data field
    /// (MSB-aligned, the spec's 7 to 32 convention) so it round-trips exactly.
    pub(crate) fn to_ump(self, group: MidiGroup) -> Ump {
        let (zone, members) = self.zone_and_count();
        Message::Midi2(
            Address {
                group,
                channel: zone.manager_channel(),
            },
            Voice2::Registered {
                controller: Rpn::MPE_CONFIGURATION,
                value: RegisteredData::new(U7::masked(members), U7::MIN).into(),
            },
        )
        .into()
    }
}

#[cfg(test)]
mod tests;
