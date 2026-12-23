//! The Lower and Upper Zones of MPE 1.1 and the Member Channels each claims (M1-100 sections 1.5.1
//! and 2.2.1).

use core::ops::Range;

use tutti_midi1::MidiChannel;

mod member_count;

pub use member_count::MemberCount;

/// Which of the two Zones of MPE 1.1, the Lower Zone or the Upper Zone, a configuration describes
/// (M1-100 sections 1.5.1 and 2.2.1). Channels here are [`MidiChannel`]s, 0-indexed as UMP carries them: the spec's Channel 1 is `0` and its
/// Channel 16 is `15`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Kind {
    /// The Lower Zone: Manager Channel 1, Member Channels counting up from Channel 2.
    Lower,
    /// The Upper Zone: Manager Channel 16, Member Channels counting down from Channel 15.
    Upper,
}

impl Kind {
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

/// The configuration of one MPE 1.1 Zone: its kind and its number of Member Channels (M1-100
/// sections 2.2.1 and 2.2.3, "Zone configurations"). The Lower Zone's Manager Channel is channel 1 and its Member Channels are 2
/// upward; the Upper Zone's Manager Channel is channel 16 and its Member Channels count down from
/// 15.
///
/// Every `(kind, member_count)` is a configuration. Two zones may overlap, because one zone's Manager
/// Channel may be a Member Channel of the other's.
///
/// # Examples
///
/// ```
/// use tutti_mpe::zone::MemberCount;
/// use tutti_mpe::zone::{Configuration, Kind};
///
/// let configuration = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
/// assert_eq!(configuration.manager_channel().get(), 0);
/// assert_eq!(configuration.lowest_member_channel().get(), 1);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Configuration {
    kind: Kind,
    member_count: MemberCount,
}

impl Configuration {
    /// The configuration of the zone of `kind` with `member_count` Member Channels.
    #[must_use]
    pub const fn new(kind: Kind, member_count: MemberCount) -> Self {
        Self { kind, member_count }
    }

    /// Whether it is the Lower or the Upper Zone.
    #[inline]
    #[must_use]
    pub const fn kind(self) -> Kind {
        self.kind
    }

    /// How many Member Channels the zone claims.
    #[inline]
    #[must_use]
    pub const fn member_count(self) -> MemberCount {
        self.member_count
    }

    /// The zone's Manager Channel. Zone-wide messages (bend, pressure) arrive here.
    #[inline]
    #[must_use]
    pub const fn manager_channel(self) -> MidiChannel {
        self.kind.manager_channel()
    }

    /// The lowest numbered Member Channel (M1-100 section 2.2.4.3): the first of
    /// [`member_channels`](Self::member_channels). A zone has at least one, so it always exists.
    #[must_use]
    pub const fn lowest_member_channel(self) -> MidiChannel {
        MidiChannel::masked(self.member_numbers().start)
    }

    /// The Member Channels, in ascending order.
    pub fn member_channels(
        self,
    ) -> impl ExactSizeIterator<Item = MidiChannel> + DoubleEndedIterator + Clone {
        self.member_numbers().map(MidiChannel::masked)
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
        self.member_numbers().contains(&channel.get())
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
    const fn member_numbers(self) -> Range<u8> {
        let count = self.member_count.get();
        match self.kind {
            Kind::Lower => 1..count + 1,
            Kind::Upper => MidiChannel::MAX.get() - count..MidiChannel::MAX.get(),
        }
    }
}

/// The reason a list of zones is not valid [`Zones`](crate::Zones): it is empty, or two
/// zones share a channel (M1-100 section 2.2.1: "No MIDI Channel shall be assigned to more than
/// one Zone").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The list holds no zone.
    #[error("no MPE zone")]
    Empty,
    /// Two zones use the same channel. Two zones of the same kind always do, because they share
    /// the Manager Channel.
    #[error("MPE zones share a channel")]
    Overlap,
}

#[cfg(test)]
mod tests;
