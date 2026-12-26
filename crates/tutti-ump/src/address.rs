//! Where a message goes: a Group and a Channel.

mod group;

pub use group::Group;
use tutti_midi1::MidiChannel;

/// Where a note or controller message goes: a [`Group`] and a channel in it.
///
/// A *channel* is one of 16 numbered parts of a Group, and often each plays a different sound. A
/// [`Group`] is a whole set of 16 channels, like one cable. Addresses sort by Group, then
/// channel.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::MidiChannel;
/// use tutti_ump::{Address, Group};
///
/// let drums = Address { group: Group::MIN, channel: MidiChannel::new(9).unwrap() };
/// let next = Address { group: Group::new(1).unwrap(), channel: MidiChannel::MIN };
/// assert!(drums < next);
/// // Printed as people count them, from 1.
/// assert_eq!(drums.to_string(), "1:10");
///
/// // A bare channel is in the first Group.
/// assert_eq!(Address::from(MidiChannel::MIN).group, Group::MIN);
/// ```
///
/// M2-104 section 2.1.2 (UMP Format Commonly Used Fields: the Group and Channel fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Address {
    /// The set of 16 channels.
    pub group: Group,
    /// The channel within the Group.
    pub channel: MidiChannel,
}

/// Writes `group:channel`, both counted from 1: the first Group's tenth channel is `1:10`.
impl core::fmt::Display for Address {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}:{}", self.group, self.channel)
    }
}

/// Puts a channel in the first Group, [`Group::MIN`], which a device with one cable uses.
impl From<MidiChannel> for Address {
    #[inline]
    fn from(channel: MidiChannel) -> Self {
        Address {
            group: Group::MIN,
            channel,
        }
    }
}
