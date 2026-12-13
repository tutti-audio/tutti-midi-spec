//! The channels of an MPE 1.1 zone: its side, how many Member Channels it claims and where they sit
//! (M1-100 section 2.2.1).

use core::ops::Range;

use tutti_midi1::MidiChannel;

use crate::MemberCount;

mod span;

pub use span::{Span, SpanError};

/// Which of the two zones of MPE 1.1 (M1-100 section 2.2.1), the Lower Zone or the Upper Zone, a configuration describes. Channels
/// here are [`MidiChannel`]s, 0-indexed as UMP carries them: the spec's Channel 1 is `0` and its
/// Channel 16 is `15`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Side {
    /// The Lower Zone: Manager Channel 1, Member Channels counting up from Channel 2.
    Lower,
    /// The Upper Zone: Manager Channel 16, Member Channels counting down from Channel 15.
    Upper,
}

impl Side {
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

/// Which channels one MPE 1.1 zone uses: its side and its number of Member Channels (M1-100
/// section 2.2.1). The Lower Zone's Manager Channel is channel 1 and its Member Channels are 2
/// upward; the Upper Zone's Manager Channel is channel 16 and its Member Channels count down from
/// 15.
///
/// Every `(side, member_count)` is a layout. Two zones may overlap, because one zone's Manager
/// Channel may be a Member Channel of the other's.
///
/// # Examples
///
/// ```
/// use tutti_mpe::MemberCount;
/// use tutti_mpe::zone::{Layout, Side};
///
/// let layout = Layout::new(Side::Lower, MemberCount::new(7).unwrap());
/// assert_eq!(layout.manager_channel().get(), 0);
/// assert_eq!(layout.first_member().get(), 1);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Layout {
    side: Side,
    member_count: MemberCount,
}

impl Layout {
    /// The layout of the zone on `side` with `member_count` Member Channels.
    #[must_use]
    pub const fn new(side: Side, member_count: MemberCount) -> Self {
        Self { side, member_count }
    }

    /// Which side it is on.
    #[inline]
    #[must_use]
    pub const fn side(self) -> Side {
        self.side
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
        self.side.manager_channel()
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
        let count = self.member_count.get();
        match self.side {
            Side::Lower => 1..count + 1,
            Side::Upper => MidiChannel::MAX.get() - count..MidiChannel::MAX.get(),
        }
    }
}

/// The reason a list of zones is not valid [`Mpe11Zones`](crate::Mpe11Zones): it is empty, or two
/// zones share a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The list holds no zone.
    #[error("no MPE zone")]
    Empty,
    /// Two zones use the same channel. Two zones on the same side always do, because they share
    /// the Manager Channel.
    #[error("MPE zones share a channel")]
    Overlap,
}

#[cfg(test)]
mod tests;
