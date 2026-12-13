//! The channels of an MPE Profile zone (M2-120 §2.1, §3.1). The Profile's own zone types are in
//! the `tutti-midi-ci-profiles` crate, which uses this one.

use core::ops::Range;

use tutti_midi1::MidiChannel;

use crate::MemberCount;

/// The channels of one zone of the MPE Profile (MIDI-CI): a Manager Channel with 1 to 15 Member
/// Channels above it, ending by channel 16. The Profile describes it as "Contiguous MIDI Channels
/// comprising a Manager Channel and one or more Member Channels" (M2-120 §2.1). The Manager Channel is the lowest and may be any
/// channel, and the Member Channels are the `members` above it, so the zone ends by channel 16
/// (§3.1 steps 3 and 5). A [`Layout`](super::Layout) is the MPE 1.1 zone, whose Manager Channel is
/// fixed by its side.
///
/// The count is of Member Channels, as M1-100's is. The Profile's Number of Channels counts the
/// Manager Channel too, and the Profile's wire edge converts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(
        try_from = "(MidiChannel, MemberCount)",
        into = "(MidiChannel, MemberCount)"
    )
)]
pub struct Span {
    manager: MidiChannel,
    members: MemberCount,
}

/// A Manager Channel and a Member Channel count whose zone runs past channel 16.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error(
    "a zone of {} Member Channels above Channel {} runs past Channel 16",
    .members.get(),
    .manager.get() + 1
)]
pub struct SpanError {
    /// The Manager Channel.
    pub manager: MidiChannel,
    /// The Member Channel count.
    pub members: MemberCount,
}

impl TryFrom<(MidiChannel, MemberCount)> for Span {
    type Error = SpanError;

    /// The zone of `members` Member Channels above `manager`.
    ///
    /// # Errors
    ///
    /// [`SpanError`] when it would run past channel 16.
    fn try_from((manager, members): (MidiChannel, MemberCount)) -> Result<Self, Self::Error> {
        Self::new(manager, members).ok_or(SpanError { manager, members })
    }
}

impl From<Span> for (MidiChannel, MemberCount) {
    fn from(span: Span) -> Self {
        (span.manager, span.members)
    }
}

impl Span {
    /// The zone of `members` Member Channels above `manager`, or `None` when it would run past
    /// channel 16.
    #[must_use]
    pub const fn new(manager: MidiChannel, members: MemberCount) -> Option<Self> {
        if manager.get() + members.get() <= MidiChannel::MAX.get() {
            Some(Self { manager, members })
        } else {
            None
        }
    }

    /// The Manager Channel.
    #[must_use]
    pub const fn manager(self) -> MidiChannel {
        self.manager
    }

    /// How many Member Channels the zone has.
    #[must_use]
    pub const fn members(self) -> MemberCount {
        self.members
    }

    /// The Member Channels, in ascending order.
    pub fn member_channels(self) -> impl ExactSizeIterator<Item = MidiChannel> + Clone {
        self.member_numbers().map(MidiChannel::masked)
    }

    /// Whether `channel` is the Manager or a Member.
    #[must_use]
    pub const fn contains(self, channel: MidiChannel) -> bool {
        channel.get() >= self.manager.get() && channel.get() <= self.last()
    }

    /// Whether the two zones share a channel.
    #[must_use]
    pub const fn overlaps(self, other: Self) -> bool {
        self.manager.get() <= other.last() && other.manager.get() <= self.last()
    }

    /// The Member Channel numbers.
    const fn member_numbers(self) -> Range<u8> {
        self.manager.get() + 1..self.last() + 1
    }

    /// The number of the zone's last channel.
    const fn last(self) -> u8 {
        self.manager.get() + self.members.get()
    }
}
