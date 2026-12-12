//! A Group and a Channel within it.

mod group_channel_index;
mod midi_channel;
mod midi_group;
mod midi_set;

pub use group_channel_index::GroupChannelIndex;
pub use midi_channel::MidiChannel;
pub use midi_group::MidiGroup;
pub use midi_set::{MidiSet, MidiSetIter, MidiSlot};

/// A Group and a Channel within it.
///
/// Ordered by Group, then Channel, which is [`index`](Self::index)'s order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Address {
    /// The Group.
    pub group: MidiGroup,
    /// The Channel in that Group.
    pub channel: MidiChannel,
}

impl Address {
    /// `channel` in the first Group, the Group a single-group sender uses.
    #[inline]
    #[must_use]
    pub const fn first(channel: MidiChannel) -> Self {
        Address {
            group: MidiGroup::FIRST,
            channel,
        }
    }

    /// `channel` in `group`.
    #[inline]
    #[must_use]
    pub const fn new(group: MidiGroup, channel: MidiChannel) -> Self {
        Address { group, channel }
    }

    /// The Group and Channel as one table index, `0..256`: the group's
    /// [`index`](MidiGroup::index) times sixteen, plus the channel's.
    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self.group.index() * MidiChannel::COUNT as usize + self.channel.index()
    }

    /// The address at table position `index` ([`index`](Self::index)'s
    /// inverse), or `None` from 256 up.
    #[inline]
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        if index < 256 {
            Some(Self::from_lane(index as u8))
        } else {
            None
        }
    }

    /// The address of the table position `lane`: the Group in its high four
    /// bits, the Channel in its low four.
    #[inline]
    pub(crate) const fn from_lane(lane: u8) -> Self {
        Address {
            group: MidiGroup::masked(lane >> 4),
            channel: MidiChannel::masked(lane),
        }
    }
}

/// `group:channel`, each the 1-based number a person reads (`MidiGroup`'s and
/// `MidiChannel`'s `Display`): group 1, channel 10 is `1:10`.
///
/// ```
/// use tutti_ump::{Address, MidiChannel, MidiGroup};
///
/// let address = Address::new(MidiGroup::new(0).unwrap(), MidiChannel::new(9).unwrap());
/// assert_eq!(address.to_string(), "1:10");
/// ```
impl core::fmt::Display for Address {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}:{}", self.group, self.channel)
    }
}

/// A channel in the first Group, as [`Address::first`].
impl From<MidiChannel> for Address {
    #[inline]
    fn from(channel: MidiChannel) -> Self {
        Address::first(channel)
    }
}
