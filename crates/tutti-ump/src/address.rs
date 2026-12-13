//! A Group and a Channel within it.

mod midi_group;

pub use midi_group::MidiGroup;
use tutti_midi1::MidiChannel;

/// A Group and a Channel within it.
///
/// Ordered by Group, then Channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Address {
    /// The Group.
    pub group: MidiGroup,
    /// The Channel in that Group.
    pub channel: MidiChannel,
}

/// `group:channel`, each the 1-based number a person reads (`MidiGroup`'s and
/// `MidiChannel`'s `Display`): group 1, channel 10 is `1:10`.
///
/// ```
/// use tutti_ump::{Address, MidiGroup};
/// use tutti_ump::midi1::MidiChannel;
///
/// let address = Address { group: MidiGroup::new(0).unwrap(), channel: MidiChannel::new(9).unwrap() };
/// assert_eq!(address.to_string(), "1:10");
/// ```
impl core::fmt::Display for Address {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}:{}", self.group, self.channel)
    }
}

/// A channel in the first Group ([`MidiGroup::MIN`]), the Group a single-group sender uses.
impl From<MidiChannel> for Address {
    #[inline]
    fn from(channel: MidiChannel) -> Self {
        Address {
            group: MidiGroup::MIN,
            channel,
        }
    }
}
