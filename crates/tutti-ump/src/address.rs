//! A Group and a Channel within it.

mod group;

pub use group::Group;
use tutti_midi1::MidiChannel;

/// A Group and a Channel within it.
///
/// M2-104 section 2.1.2 (UMP Format Commonly Used Fields: the Group and Channel fields).
///
/// Ordered by Group, then Channel.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::MidiChannel;
/// use tutti_ump::{Address, Group};
///
/// let a = Address { group: Group::MIN, channel: MidiChannel::new(9).unwrap() };
/// assert!(a < Address { group: Group::new(1).unwrap(), channel: MidiChannel::MIN });
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Address {
    /// The Group.
    pub group: Group,
    /// The Channel in that Group.
    pub channel: MidiChannel,
}

/// `group:channel`, each the 1-based number a person reads (`Group`'s and
/// `MidiChannel`'s `Display`): group 1, channel 10 is `1:10`.
///
/// ```
/// use tutti_ump::{Address, Group};
/// use tutti_ump::midi1::MidiChannel;
///
/// let address = Address { group: Group::new(0).unwrap(), channel: MidiChannel::new(9).unwrap() };
/// assert_eq!(address.to_string(), "1:10");
/// ```
impl core::fmt::Display for Address {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}:{}", self.group, self.channel)
    }
}

/// A channel in the first Group ([`Group::MIN`], Group 0), which a device with a
/// single cable uses: `Address::from(channel).group == Group::MIN`.
impl From<MidiChannel> for Address {
    #[inline]
    fn from(channel: MidiChannel) -> Self {
        Address {
            group: Group::MIN,
            channel,
        }
    }
}
