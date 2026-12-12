//! The channels of an MPE 1.1 zone: its side, how many Member Channels it claims and where they sit.

use tutti_ump::MidiChannel;
use tutti_units::Unit;

use crate::{MpeChannels, MpeZoneSpan};

/// Which of the two RP-053 zones an MPE 1.1 configuration describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MpeZone {
    /// Master on channel 0, members counting up from channel 1.
    Lower,
    /// Master on channel 15, members counting down from channel 14.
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

    /// The zone's master channel: `0` for the lower zone, `15` for the upper
    /// one. Zone-wide messages (bend, pressure) arrive here, and so does the
    /// zone's MPE Configuration Message.
    #[inline]
    #[must_use]
    pub const fn master_channel(self) -> MidiChannel {
        match self {
            Self::Lower => MidiChannel::MIN,
            Self::Upper => MidiChannel::MAX,
        }
    }
}

/// How many Member Channels an MPE zone claims: `1..=15`, the sixteen
/// channels less the zone's own master (RP-053). A count of `0` is not a
/// zone: in an MPE Configuration Message it disables one
/// ([`Mcm::Disable`](crate::Mcm::Disable)). A Profile zone has at most the channels above its
/// Manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 1..=15", valid = |raw| raw >= 1 && raw <= 15))]
pub struct MemberCount(u8);

/// Where a zone's channels sit: its master (MPE 1.1's Master, the Profile's
/// Manager) and the member channels beside it, which are the part of a zone
/// that every kind shares. The master is the channel directly below the
/// members, or on channel 16 directly above them, and the whole zone ends by
/// channel 16.
///
/// A zone of either kind, MPE 1.1 or a MIDI-CI MPE Profile one, hands its layout out
/// ([`Mpe11Zone::layout`](crate::Mpe11Zone::layout) and the Profile zone's `layout`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "MpeLayoutRaw", into = "MpeLayoutRaw")
)]
pub struct MpeLayout {
    master: MidiChannel,
    first_member: MidiChannel,
    member_count: MemberCount,
}

/// The persisted shape of an [`MpeLayout`], checked by `TryFrom` on the way
/// back in.
#[cfg(feature = "serde")]
#[derive(serde::Serialize, serde::Deserialize)]
struct MpeLayoutRaw {
    master: MidiChannel,
    first_member: MidiChannel,
    member_count: MemberCount,
}

/// A master, first member and member count that are not a layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("an MPE layout's master is directly below its members, or channel 16 directly above them")]
pub struct MpeLayoutError;

#[cfg(feature = "serde")]
impl From<MpeLayout> for MpeLayoutRaw {
    fn from(l: MpeLayout) -> Self {
        Self {
            master: l.master,
            first_member: l.first_member,
            member_count: l.member_count,
        }
    }
}

#[cfg(feature = "serde")]
impl TryFrom<MpeLayoutRaw> for MpeLayout {
    type Error = MpeLayoutError;

    fn try_from(raw: MpeLayoutRaw) -> Result<Self, Self::Error> {
        Self::try_from((raw.master, raw.first_member, raw.member_count))
    }
}

impl TryFrom<(MidiChannel, MidiChannel, MemberCount)> for MpeLayout {
    type Error = MpeLayoutError;

    /// The layout of `member_count` members from `first_member` up with
    /// `master` directly below the first (an MPE 1.1 lower zone, a Profile
    /// zone) or on channel 16 directly above the last (an MPE 1.1 upper zone),
    /// given as `(master, first_member, member_count)`; any other placement is
    /// refused.
    fn try_from(
        (master, first_member, member_count): (MidiChannel, MidiChannel, MemberCount),
    ) -> Result<Self, MpeLayoutError> {
        let end = first_member.get() + member_count.get();
        let below = master.get() + 1 == first_member.get();
        let above = master.get() == MidiChannel::MAX.get() && master.get() == end;
        if end <= (MidiChannel::MAX.get() + 1) && (below || above) {
            Ok(Self::unchecked(master, first_member, member_count))
        } else {
            Err(MpeLayoutError)
        }
    }
}

impl MpeLayout {
    /// A layout its caller has placed as the `TryFrom` of a master, first member and
    /// member count requires.
    pub const fn unchecked(
        master: MidiChannel,
        first_member: MidiChannel,
        member_count: MemberCount,
    ) -> Self {
        Self {
            master,
            first_member,
            member_count,
        }
    }

    /// The zone's master channel. Zone-wide messages (bend, pressure) arrive
    /// here.
    #[inline]
    #[must_use]
    pub const fn master_channel(&self) -> MidiChannel {
        self.master
    }

    /// How many member channels the zone claims.
    #[inline]
    #[must_use]
    pub const fn member_count(&self) -> MemberCount {
        self.member_count
    }

    /// How many channels the zone has, the master and its members.
    ///
    /// # Panics
    ///
    /// Never: a zone has at most 15 members, so the count is at most 16.
    #[inline]
    #[must_use]
    pub const fn channel_count(&self) -> MpeChannels {
        MpeChannels::new(self.member_count.get() + 1).unwrap()
    }

    /// The lowest member channel: the first of
    /// [`member_channels`](Self::member_channels). A zone has at least one
    /// member, so it always exists.
    #[inline]
    #[must_use]
    pub const fn first_member(&self) -> MidiChannel {
        self.first_member
    }

    /// The member channels, in ascending order.
    pub fn member_channels(&self) -> impl Iterator<Item = MidiChannel> + Clone {
        let first = self.first_member.get();
        (first..first + self.member_count.get()).filter_map(MidiChannel::new)
    }

    /// Reports whether `channel` is the zone's master.
    #[inline]
    #[must_use]
    pub fn is_master_channel(&self, channel: MidiChannel) -> bool {
        channel == self.master
    }

    /// Reports whether `channel` is one of the zone's member channels (never
    /// the master).
    #[inline]
    #[must_use]
    pub fn is_member_channel(&self, channel: MidiChannel) -> bool {
        (self.first_member.get()..self.first_member.get() + self.member_count.get())
            .contains(&channel.get())
    }

    /// Reports whether `channel` belongs to the zone in either role.
    #[inline]
    #[must_use]
    pub fn handles_channel(&self, channel: MidiChannel) -> bool {
        self.span().contains(channel)
    }

    /// The channels the zone occupies, master included, as a span from its
    /// lowest channel.
    pub(crate) fn span(&self) -> MpeZoneSpan {
        let lowest = MidiChannel::masked(self.master.get().min(self.first_member.get()));
        // `new` keeps the zone's last channel by 16.
        MpeZoneSpan::new(lowest, self.channel_count()).expect("a zone ends by channel 16")
    }
}

#[cfg(test)]
mod tests;
