//! The small values inside Profile messages: Channel counts, on or off, and lists of Profiles.
//!
//! Messages are in [`message::Message`](crate::message::Message). The conversation is in
//! [`profile_configuration::initiator::Initiator`](crate::profile_configuration::initiator::Initiator).

// Destinations follow each message's table in M2-101 §7: the four reports always go to the
// Broadcast MUID, the rest to one MUID, and Profile Specific Data to either (§7.12). A message
// with the wrong kind of destination decodes as NotUnderstood (WrongDestination). A Message
// Format Version 1 device sends no Number of Channels field, so `channels` is None (§5.3).
// `Id::from_bytes` refuses what `to_bytes` could not give back (§7.3.1).

// Destinations follow each message's table in M2-101 §7: the four reports always go to the
// Broadcast MUID, the rest to one MUID, and Profile Specific Data to either (§7.12). A message
// with the wrong kind of destination decodes as NotUnderstood (WrongDestination). A Message
// Format Version 1 device sends no Number of Channels field, so `channels` is None (§5.3).
// `Id::from_bytes` refuses what `to_bytes` could not give back (§7.3.1).

use alloc::vec::Vec;
use tutti_units::Unit;

use tutti_midi1::data_types::U28;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::function_block::MidiCiVersion;

use super::id;
use crate::header::{self, DeviceId, Header};
use crate::seven_bit::SevenBitData;

/// How many Channels a Profile uses, or is asked to use: 0 to 16383 (M2-101 §7.8, §7.10, §7.11).
///
/// The count includes the first Channel, the Manager. 0 means "as wide as the Group or Function
/// Block addressed".
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::NumberOfChannels;
///
/// assert_eq!(NumberOfChannels::new(4).unwrap().get(), 4);
/// assert!(NumberOfChannels::new(16_384).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "a 14-bit Channel count", valid = |raw| raw <= 0x3FFF))]
pub struct NumberOfChannels(u16);

impl NumberOfChannels {
    /// `0x0000`: the width of the Group or Function Block addressed.
    pub(crate) const BY_ADDRESS: Self = Self::new(0).unwrap();
    /// The most the field holds, 16383.
    pub const MAX: u16 = U14::MAX.get();

    /// Whether the field is 0, the Group or Function Block's own width.
    #[must_use]
    pub(crate) const fn is_by_address(self) -> bool {
        self.get() == 0
    }
}

impl From<U14> for NumberOfChannels {
    /// The field's 14 bits are every count.
    fn from(wire: U14) -> Self {
        Self::new(wire.get()).unwrap()
    }
}

impl From<NumberOfChannels> for U14 {
    fn from(channels: NumberOfChannels) -> Self {
        // The range is 14 bits: nothing is masked off.
        U14::masked(channels.get())
    }
}

/// Whether a Profile is on (M2-101 §7.3.2, §7.3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    /// Supported and on.
    Enabled,
    /// Supported but off.
    Disabled,
}

/// A list of Profiles too long to send: the count has 14 bits (M2-101 §7.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("{} Profile Ids do not fit a 14-bit count (at most {})", .len, List::MAX_LEN)]
pub struct ListError {
    /// How long the list was.
    pub len: usize,
}

/// A list of at most 16383 Profile Ids, the most a reply can carry.
///
/// See M2-101 §7.3, Table 18 (the lists of Profile IDs).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::{id::Id, List};
///
/// let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
/// let list = List::try_from(vec![id]).unwrap();
/// assert_eq!(list.as_slice(), [id]);
/// assert!(List::try_from(vec![id; List::MAX_LEN + 1]).is_err());
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct List(Vec<id::Id>);

impl List {
    /// The longest list, 16383.
    pub const MAX_LEN: usize = 0x3FFF;

    /// Returns the list of `ids`, or `None` if there are more than [`MAX_LEN`](Self::MAX_LEN).
    ///
    /// See the [`Lists`] example.
    #[must_use]
    pub fn new(ids: Vec<id::Id>) -> Option<Self> {
        Self::try_from(ids).ok()
    }

    /// Returns the Ids.
    #[must_use]
    pub fn as_slice(&self) -> &[id::Id] {
        &self.0
    }
}

impl<'a> IntoIterator for &'a List {
    type Item = &'a id::Id;
    type IntoIter = core::slice::Iter<'a, id::Id>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl TryFrom<Vec<id::Id>> for List {
    type Error = ListError;

    fn try_from(ids: Vec<id::Id>) -> Result<Self, ListError> {
        if ids.len() > Self::MAX_LEN {
            return Err(ListError { len: ids.len() });
        }
        Ok(Self(ids))
    }
}

/// The two lists of a reply about Profiles: those on and those off (M2-101 §7.3).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::{id::Id, List, Lists};
///
/// let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
/// let lists = Lists::new(List::new(vec![id]).unwrap(), List::default());
/// assert_eq!(lists.enabled(), [id]);
/// assert!(lists.disabled().is_empty());
/// assert!(Lists::none().enabled().is_empty());
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lists {
    enabled: List,
    disabled: List,
}

impl Lists {
    /// Creates the lists of the Profiles that are on and those that are off.
    ///
    /// See the [`Lists`] example.
    #[must_use]
    pub fn new(enabled: List, disabled: List) -> Self {
        Self { enabled, disabled }
    }

    /// Returns two empty lists: no Profiles (M2-101 §7.13).
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Returns the Profiles that are on.
    #[must_use]
    pub fn enabled(&self) -> &[id::Id] {
        self.enabled.as_slice()
    }

    /// Returns the Profiles that are off.
    #[must_use]
    pub fn disabled(&self) -> &[id::Id] {
        self.disabled.as_slice()
    }

    pub(crate) fn encode_body(&self, out: &mut impl Extend<u8>) {
        for list in [&self.enabled, &self.disabled] {
            // A `List` holds its length to 14 bits.
            out.extend(
                U14::from_len(list.as_slice().len())
                    .unwrap_or(U14::MAX)
                    .to_le_bytes(),
            );
            for id in list.as_slice() {
                out.extend(id.to_bytes());
            }
        }
    }
}

/// Data that a Profile's own specification defines (M2-101 §7.12, Table 28).
///
/// It carries an address, a Profile and the bytes. A message to everybody is at most 512 bytes in
/// all, so every receiver can take it in (§7.12, §3.3.3). This message is not split: a Profile
/// that needs more sends several.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::header::{Destination, Header};
/// use tutti_midi_ci::profile_configuration::{id::Id, SpecificData};
/// use tutti_midi_ci::seven_bit::SevenBitData;
/// use tutti_midi1::data_types::U28;
///
/// let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
/// let header = Header::new(Muid::new(0x42).unwrap());
/// let small = SevenBitData::<U28>::try_from(vec![1, 2, 3]).unwrap();
/// assert!(SpecificData::new(header, Destination::Broadcast, id, small).is_some());
///
/// let big = SevenBitData::<U28>::try_from(vec![0; 600]).unwrap();
/// assert!(SpecificData::new(header, Destination::Broadcast, id, big).is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SpecificData {
    header: Header,
    destination: header::Destination,
    profile: id::Id,
    data: SevenBitData<U28>,
}

impl SpecificData {
    /// The Sub-ID#2 of the Profile Specific Data message, `0x2F` (M2-101 §7.12).
    pub const SUB_ID_2: U7 = U7::new(0x2F).unwrap();
}

impl SpecificData {
    /// The most data bytes a message to everybody carries, 488 (512 less the rest of the message).
    pub const BROADCAST_MAX_DATA: usize = 512 - 24;

    /// Creates the message that sends `data` for `profile` from `header` to `destination`.
    ///
    /// Returns `None` for a broadcast of more than [`BROADCAST_MAX_DATA`](Self::BROADCAST_MAX_DATA)
    /// bytes. A message that is received is read whatever its size.
    pub fn new(
        header: Header,
        destination: header::Destination,
        profile: id::Id,
        data: SevenBitData<U28>,
    ) -> Option<Self> {
        if destination == header::Destination::Broadcast
            && data.as_bytes().len() > Self::BROADCAST_MAX_DATA
        {
            return None;
        }
        Some(Self::new_unchecked(header, destination, profile, data))
    }

    /// The message as it was received, whatever its size.
    pub(crate) fn new_unchecked(
        header: Header,
        destination: header::Destination,
        profile: id::Id,
        data: SevenBitData<U28>,
    ) -> Self {
        Self {
            header,
            destination,
            profile,
            data,
        }
    }

    /// Returns the sender and address.
    #[must_use]
    pub fn header(&self) -> Header {
        self.header
    }

    /// Returns who it is for: one device, or everybody.
    #[must_use]
    pub fn destination(&self) -> header::Destination {
        self.destination
    }

    /// Returns the Profile.
    #[must_use]
    pub fn profile(&self) -> id::Id {
        self.profile
    }

    /// Returns the bytes.
    #[must_use]
    pub fn data(&self) -> &SevenBitData<U28> {
        &self.data
    }
}

/// Where to turn a Profile on or off, and on how many Channels.
///
/// Only a Channel has a count. A Group or Function Block has none to get wrong (M2-101 §7.8,
/// §7.10, §7.11).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels};
/// use tutti_midi1::MidiChannel;
///
/// let on = Destination::Channel {
///     channel: MidiChannel::MIN,
///     channels: NumberOfChannels::new(2).unwrap(),
/// };
/// assert_eq!(on.address(), DeviceId::Channel(MidiChannel::MIN));
/// assert_eq!(on.channels().get(), 2);
/// assert_eq!(Destination::Group.channels().get(), 0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    /// One Channel, the first of the Channels the Profile uses.
    Channel {
        /// The Channel.
        channel: MidiChannel,
        /// How many Channels, counting that one. Not more than the peer's maximum (M2-102 §2.5.1).
        channels: NumberOfChannels,
    },
    /// The whole Group.
    Group,
    /// The whole Function Block.
    FunctionBlock,
}

impl Destination {
    /// Returns the Device ID the message goes to.
    ///
    /// See the [`Destination`] example.
    #[must_use]
    pub const fn address(self) -> DeviceId {
        match self {
            Self::Channel { channel, .. } => DeviceId::Channel(channel),
            Self::Group => DeviceId::Group,
            Self::FunctionBlock => DeviceId::FunctionBlock,
        }
    }

    /// The target at `address` with `channels` as the message carries them, or
    /// the count when a Group or Function Block address carries one other than 0.
    ///
    /// # Errors
    ///
    /// The count, for a Group or Function Block address.
    pub(crate) const fn from_wire(
        address: DeviceId,
        channels: NumberOfChannels,
    ) -> Result<Self, u16> {
        match address {
            DeviceId::Group | DeviceId::FunctionBlock if !channels.is_by_address() => {
                Err(channels.get())
            }
            _ => Ok(Self::from_parts(address, channels)),
        }
    }

    /// The target at `address`; `channels` is the count of a Channel and is
    /// dropped for a Group or Function Block, which have none.
    pub(crate) const fn from_parts(address: DeviceId, channels: NumberOfChannels) -> Self {
        match address {
            DeviceId::Channel(channel) => Self::Channel { channel, channels },
            DeviceId::Group => Self::Group,
            DeviceId::FunctionBlock => Self::FunctionBlock,
        }
    }

    /// Returns the Number of Channels field: 0 for a Group or Function Block.
    ///
    /// See the [`Destination`] example.
    #[must_use]
    pub const fn channels(self) -> NumberOfChannels {
        match self {
            Self::Channel { channels, .. } => channels,
            Self::Group | Self::FunctionBlock => NumberOfChannels::BY_ADDRESS,
        }
    }
}

/// Whether a Message Format Version has the Number of Channels field of Set Profile On,
/// Profile Enabled and Profile Disabled (§7.8, §7.10, §7.11): `0x02` and later.
pub(crate) const fn has_channels(message_format_version: MidiCiVersion) -> bool {
    message_format_version.get() >= 2
}

/// Appends the body of a Set Profile On, Profile Enabled or Profile Disabled: the
/// Profile Id, and the Number of Channels when `message_format_version` has the field. A Group or
/// Function Block address writes 0, the one count it can carry; a Channel without a
/// count writes 0 too.
pub(crate) fn encode_counted_body(
    device_id: DeviceId,
    message_format_version: MidiCiVersion,
    profile: id::Id,
    channels: Option<NumberOfChannels>,
    out: &mut impl Extend<u8>,
) {
    out.extend(profile.to_bytes());
    if has_channels(message_format_version) {
        let count =
            Destination::from_parts(device_id, channels.unwrap_or(NumberOfChannels::BY_ADDRESS))
                .channels();
        out.extend(U14::from(count).to_le_bytes());
    }
}

impl AsRef<[id::Id]> for List {
    fn as_ref(&self) -> &[id::Id] {
        self.as_slice()
    }
}

#[cfg(test)]
mod tests;
