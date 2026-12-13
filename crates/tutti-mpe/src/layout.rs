//! The channels of an MPE 1.1 zone: its side, how many Member Channels it claims and where they sit
//! (M1-100 section 2.2.1).

use core::ops::Range;

use tutti_midi1::{MidiChannel, U7};
use tutti_units::Unit;

/// Which of the two zones of MPE 1.1 (M1-100 section 2.2.1) a configuration describes. Channels
/// here are [`MidiChannel`]s, 0-indexed as UMP carries them: the spec's Channel 1 is `0` and its
/// Channel 16 is `15`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MpeZone {
    /// The Lower Zone: Manager Channel 1, Member Channels counting up from Channel 2.
    Lower,
    /// The Upper Zone: Manager Channel 16, Member Channels counting down from Channel 15.
    Upper,
}

impl MpeZone {
    /// The other zone.
    pub(crate) const fn other(self) -> Self {
        match self {
            Self::Lower => Self::Upper,
            Self::Upper => Self::Lower,
        }
    }

    /// The zone's Manager Channel: `0` for the Lower Zone, `15` for the Upper one. Zone-wide
    /// messages (bend, pressure) arrive here, and so does the zone's MPE Configuration Message.
    #[inline]
    #[must_use]
    pub const fn manager_channel(self) -> MidiChannel {
        match self {
            Self::Lower => MidiChannel::MIN,
            Self::Upper => MidiChannel::MAX,
        }
    }
}

/// How many Member Channels an MPE zone claims: `1..=15`, the sixteen channels less the zone's own
/// Manager Channel (M1-100 section 2.2.1). A count of `0` is not a zone: in an MPE Configuration
/// Message it disables one ([`Mcm::Disable`](crate::Mcm::Disable)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 1..=15", valid = |raw| raw >= 1 && raw <= 15))]
pub struct MemberCount(u8);

impl From<MemberCount> for U7 {
    /// The count as the data an MPE Configuration Message carries.
    fn from(count: MemberCount) -> Self {
        Self::masked(count.get())
    }
}

/// Where the channels of an MPE 1.1 zone sit: the Manager Channel at the zone's end of the
/// sixteen and the Member Channels beside it, `members` of them, counting up from Channel 2 for the
/// Lower Zone and down from Channel 15 for the Upper one (M1-100 section 2.2.1).
///
/// Every `(zone, members)` is a layout, so there is nothing to refuse: the zone ends by Channel 16
/// because a zone has at most 15 members, and one zone's Manager Channel may be a Member Channel
/// of the other's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MpeLayout {
    zone: MpeZone,
    members: MemberCount,
}

impl MpeLayout {
    /// The layout of `zone` with `members` Member Channels.
    #[must_use]
    pub const fn new(zone: MpeZone, members: MemberCount) -> Self {
        Self { zone, members }
    }

    /// Which zone it is.
    #[inline]
    #[must_use]
    pub const fn zone(self) -> MpeZone {
        self.zone
    }

    /// How many Member Channels the zone claims.
    #[inline]
    #[must_use]
    pub const fn member_count(self) -> MemberCount {
        self.members
    }

    /// The zone's Manager Channel. Zone-wide messages (bend, pressure) arrive here.
    #[inline]
    #[must_use]
    pub const fn manager_channel(self) -> MidiChannel {
        self.zone.manager_channel()
    }

    /// The lowest Member Channel: the first of [`member_channels`](Self::member_channels). A zone
    /// has at least one member, so it always exists.
    #[must_use]
    pub const fn first_member(self) -> MidiChannel {
        MidiChannel::masked(self.members().start)
    }

    /// The Member Channels, in ascending order.
    pub fn member_channels(
        self,
    ) -> impl ExactSizeIterator<Item = MidiChannel> + DoubleEndedIterator + Clone {
        self.members().map(MidiChannel::masked)
    }

    /// Whether `channel` is the zone's Manager Channel.
    #[inline]
    #[must_use]
    pub fn is_manager_channel(self, channel: MidiChannel) -> bool {
        channel == self.manager_channel()
    }

    /// Whether `channel` is one of the zone's Member Channels (never the Manager Channel).
    #[must_use]
    pub fn is_member_channel(self, channel: MidiChannel) -> bool {
        self.members().contains(&channel.get())
    }

    /// Whether `channel` belongs to the zone in either role.
    #[must_use]
    pub fn contains(self, channel: MidiChannel) -> bool {
        self.is_manager_channel(channel) || self.is_member_channel(channel)
    }

    /// Whether the two zones share a channel.
    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        self.member_channels()
            .chain([self.manager_channel()])
            .any(|channel| other.contains(channel))
    }

    /// The Member Channel numbers: the one place the channel arithmetic is written.
    const fn members(self) -> Range<u8> {
        let count = self.members.get();
        match self.zone {
            MpeZone::Lower => 1..count + 1,
            MpeZone::Upper => MidiChannel::MAX.get() - count..MidiChannel::MAX.get(),
        }
    }
}

#[cfg(test)]
mod tests;
