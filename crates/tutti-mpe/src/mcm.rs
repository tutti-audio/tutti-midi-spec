//! The MPE Configuration Message that declares a zone (M1-100 section 2.2.1, RPN 6).

use tutti_midi1::controller::{RegisteredData, Rpn};
use tutti_midi1::{MidiChannel, U7};

use crate::MemberCount;
use crate::zone::{Layout, Side};

/// An MPE Configuration Message (M1-100 section 2.2.1): the Registered Parameter Number 0/6 sent
/// on a zone's Manager Channel, whose data MSB is the zone's Number of Member MIDI Channels. It is
/// built from and written to that RPN as the triple `(MidiChannel, Rpn, RegisteredData)`: the
/// channel it is sent on, the parameter and its data. Collect the triple from the Control Change
/// messages 101, 100 and 6 of a MIDI 1.0 stream, or from a UMP Registered Controller message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mcm {
    /// Activate the zone `layout` describes, or reconfigure it.
    Configure(Layout),
    /// Deactivate the zone on this side: the message carried a count of `0`.
    Deactivate(Side),
}

/// A triple that is no MPE Configuration Message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The Registered Parameter is another than RPN 0/6.
    #[error("the Registered Parameter is {0:?}, not the MPE Configuration RPN 0/6")]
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

impl TryFrom<(MidiChannel, Rpn, RegisteredData)> for Mcm {
    type Error = Error;

    /// Decodes an MCM into the zone it addresses and what it asks. A count of `0` is the spec's
    /// deactivate-this-zone value, a [`Mcm::Deactivate`]; the count is the data's MSB and the LSB
    /// "has no function".
    ///
    /// # Errors
    ///
    /// [`Error`] names why the triple is no MCM.
    fn try_from(
        (channel, parameter, data): (MidiChannel, Rpn, RegisteredData),
    ) -> Result<Self, Error> {
        if parameter != Rpn::MPE_CONFIGURATION {
            return Err(Error::NotConfiguration(parameter));
        }
        let side = [Side::Lower, Side::Upper]
            .into_iter()
            .find(|side| side.manager_channel() == channel)
            .ok_or(Error::NotManagerChannel(channel))?;
        let count = data.msb();
        if count == U7::MIN {
            return Ok(Self::Deactivate(side));
        }
        MemberCount::new(count.get())
            .map(|member_count| Self::Configure(Layout::new(side, member_count)))
            .ok_or(Error::TooManyMembers(count))
    }
}

impl From<Mcm> for (MidiChannel, Rpn, RegisteredData) {
    /// The message as the channel it goes on (the addressed zone's Manager Channel, which is how a
    /// receiver knows the zone), [`Rpn::MPE_CONFIGURATION`] and the member count in the data MSB, `0`
    /// for [`Mcm::Deactivate`], so it round-trips with [`Mcm::try_from`].
    fn from(mcm: Mcm) -> Self {
        let count = match mcm {
            Mcm::Configure(layout) => U7::from(layout.member_count()),
            Mcm::Deactivate(_) => U7::MIN,
        };
        (
            mcm.side().manager_channel(),
            Rpn::MPE_CONFIGURATION,
            RegisteredData::new(count, U7::MIN),
        )
    }
}

impl Mcm {
    /// The side of the zone the message addresses.
    #[must_use]
    pub const fn side(self) -> Side {
        match self {
            Self::Configure(layout) => layout.side(),
            Self::Deactivate(side) => side,
        }
    }
}

#[cfg(test)]
mod tests;
