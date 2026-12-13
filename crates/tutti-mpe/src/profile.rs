//! The zone of the MPE Profile (M2-120 section 1.4 "Zone", sections 2.1 and 3.1). The Profile's
//! own zone types are in the `tutti-midi-ci-profiles` crate, which uses this one.

use core::ops::Range;

use tutti_midi1::MidiChannel;

use crate::zone::MemberCount;

/// The channels of one Zone of the MPE Profile (M2-120 section 1.4: "Contiguous MIDI Channels
/// comprising a Manager Channel and one or more Member Channels"): a Manager Channel with 1 to 15
/// Member Channels above it, ending by channel 16.
///
/// The Manager Channel is the lowest of the Zone and may be any channel (M2-120 section 2.1), and
/// the Member Channels are the `member_count` channels above it, so the Zone ends by channel 16
/// (section 3.1 steps 3 and 5). A [`zone::Configuration`](crate::zone::Configuration) is the
/// MPE 1.1 zone (M1-100), whose Manager Channel is fixed by its kind.
///
/// The count is of Member Channels, as M1-100's is. The Profile's Number of Channels counts the
/// Manager Channel too, and the Profile's wire edge converts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Zone {
    manager_channel: MidiChannel,
    member_count: MemberCount,
}

impl From<Zone> for (MidiChannel, MemberCount) {
    fn from(zone: Zone) -> Self {
        (zone.manager_channel, zone.member_count)
    }
}

/// The serde form of a zone is the pair of its Manager Channel and Member Channel count; reading
/// one refuses a zone that runs past channel 16.
#[cfg(feature = "serde")]
impl serde::Serialize for Zone {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (self.manager_channel, self.member_count).serialize(serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Zone {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;

        let (manager_channel, member_count) =
            <(MidiChannel, MemberCount)>::deserialize(deserializer)?;
        Self::new(manager_channel, member_count).ok_or_else(|| {
            D::Error::custom(format_args!(
                "a zone of {} Member Channels above Channel {} runs past Channel 16",
                member_count.get(),
                manager_channel.get() + 1
            ))
        })
    }
}

impl Zone {
    /// The zone of `member_count` Member Channels above `manager_channel`, or `None` when it would
    /// run past channel 16.
    #[must_use]
    pub const fn new(manager_channel: MidiChannel, member_count: MemberCount) -> Option<Self> {
        if manager_channel.get() + member_count.get() <= MidiChannel::MAX.get() {
            Some(Self {
                manager_channel,
                member_count,
            })
        } else {
            None
        }
    }

    /// The Manager Channel.
    #[must_use]
    pub const fn manager_channel(self) -> MidiChannel {
        self.manager_channel
    }

    /// How many Member Channels the zone has.
    #[must_use]
    pub const fn member_count(self) -> MemberCount {
        self.member_count
    }

    /// The Member Channels, in ascending order.
    pub fn member_channels(self) -> impl ExactSizeIterator<Item = MidiChannel> + Clone {
        self.member_numbers().map(MidiChannel::masked)
    }

    /// Whether `channel` is the Manager or a Member.
    #[must_use]
    pub const fn contains(self, channel: MidiChannel) -> bool {
        channel.get() >= self.manager_channel.get() && channel.get() <= self.last()
    }

    /// Whether the two zones share a channel.
    #[must_use]
    pub const fn overlaps(self, other: Self) -> bool {
        self.manager_channel.get() <= other.last() && other.manager_channel.get() <= self.last()
    }

    /// The Member Channel numbers.
    const fn member_numbers(self) -> Range<u8> {
        self.manager_channel.get() + 1..self.last() + 1
    }

    /// The number of the zone's last channel.
    const fn last(self) -> u8 {
        self.manager_channel.get() + self.member_count.get()
    }
}

#[cfg(test)]
mod tests;
