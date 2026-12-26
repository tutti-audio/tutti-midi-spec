//! Zones as the MIDI-CI MPE Profile lays them out (M2-120).
//!
//! MIDI-CI lets two devices agree on features, and a *Profile* is one agreed way of behaving. The
//! MPE Profile's zones are not fixed to the two ends of the 16 channels, as MPE 1.1's are
//! ([`zone`](crate::zone)). The rest of the Profile is in the `tutti-midi-ci-profiles` crate.

use core::ops::Range;

use tutti_midi1::MidiChannel;

use crate::zone::MemberCount;

/// One zone of the MPE Profile: a Manager Channel and the Member Channels above it.
///
/// Use [`zone::Configuration`](crate::zone::Configuration) instead for plain MPE 1.1, where the
/// Manager Channel is fixed by the zone's kind.
///
/// Here the Manager Channel is the lowest of the zone and may be any channel. The zone must end by
/// channel 16. The count is of Member Channels; the Profile's "Number of Channels" counts the
/// Manager Channel too, so add one when you speak to the Profile.
///
/// # Examples
///
/// ```
/// use tutti_midi1::MidiChannel;
/// use tutti_mpe::profile::Zone;
/// use tutti_mpe::zone::MemberCount;
///
/// let members = MemberCount::new(3).unwrap();
/// // Managed from channel 5 (0 is the first), with notes on 6, 7 and 8.
/// let zone = Zone::new(MidiChannel::new(5).unwrap(), members).unwrap();
/// assert_eq!(zone.member_channels().map(|c| c.get()).collect::<Vec<_>>(), [6, 7, 8]);
/// // From channel 13, three Member Channels would pass the last channel, 15.
/// assert_eq!(Zone::new(MidiChannel::new(13).unwrap(), members), None);
///
/// let five = MidiChannel::new(5).unwrap();
/// assert_eq!(zone.manager_channel(), five);
/// assert_eq!(zone.member_count(), members);
/// assert!(zone.contains(five));
/// // A zone from channel 8 shares channel 8 with this one.
/// let next = Zone::new(MidiChannel::new(8).unwrap(), members).unwrap();
/// assert!(zone.overlaps(next));
/// ```
///
/// Specification: M2-120 section 1.4 "Zone" ("Contiguous MIDI Channels comprising a Manager
/// Channel and one or more Member Channels"), section 2.1 and section 3.1 steps 3 and 5.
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

/// Saved as the pair of its Manager Channel and Member Channel count. Reading one back refuses a
/// zone that runs past channel 16.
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
    /// Creates the zone of `member_count` Member Channels above `manager_channel`.
    ///
    /// Returns `None` if the zone would pass channel 16. See [the type's example](Self#examples).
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

    /// Returns the Manager Channel.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn manager_channel(self) -> MidiChannel {
        self.manager_channel
    }

    /// Returns how many Member Channels the zone has.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn member_count(self) -> MemberCount {
        self.member_count
    }

    /// Returns the Member Channels, lowest first.
    ///
    /// See [the type's example](Self#examples).
    pub fn member_channels(self) -> impl ExactSizeIterator<Item = MidiChannel> + Clone {
        self.member_numbers().map(MidiChannel::masked)
    }

    /// Returns whether `channel` is the zone's Manager Channel or one of its Members.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn contains(self, channel: MidiChannel) -> bool {
        channel.get() >= self.manager_channel.get() && channel.get() <= self.last()
    }

    /// Returns whether the two zones use a channel in common.
    ///
    /// See [the type's example](Self#examples).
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
