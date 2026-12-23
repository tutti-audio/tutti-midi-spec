//! The values of Profile Configuration (M2-101 §7, M2-102 §2): a Profile Id, the
//! number of Channels a Profile uses, the two lists of a Reply to Profile Inquiry,
//! and the Inquiry Target and data of the Details messages.
//!
//! The messages themselves are [`message::Message`](crate::message::Message)'s variants; the
//! Initiator's state over them is [`profile_configuration::initiator::Initiator`](crate::profile_configuration::initiator::Initiator).
//!
//! Each message's destination follows its table in M2-101 §7. The four reports
//! (Added, Removed, Enabled, Disabled) always go to the Broadcast MUID and carry
//! no `destination`; the Inquiry, the Reply, Set On, Set Off and the two Details messages
//! go to one MUID; Profile Specific Data carries a [`header::Destination`],
//! since §7.12 allows the Broadcast MUID only where the Profile defines it. A
//! message of the wrong kind decodes to an [`NotUnderstood`](crate::message::NotUnderstood) with
//! [`WrongDestination`](crate::message::Reason::WrongDestination). A device using Message Format
//! Version 1 sends no Number of Channels field, so `channels` is `None` for its messages
//! (M2-101 §5.3).
//!
//! [`id::Id::from_bytes`] refuses what [`id::Id::to_bytes`] could not give
//! back, a one-byte id followed by a non-zero byte (§7.3.1 fills the rest
//! with zeroes), and a manufacturer Profile cannot carry the id `7E`, which would
//! read back as a Standard Profile. [`List`] holds at most 16383 Profiles
//! per list, the most two 7-bit bytes can count, so a Reply it builds is always
//! writable.

use alloc::vec::Vec;
use tutti_units::Unit;

use tutti_midi1::data_types::U28;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::function_block::MidiCiVersion;

use super::id;
use crate::header::{self, DeviceId, Header};
use crate::seven_bit::SevenBitData;

/// The number of Channels a Profile uses or is requested to use (§7.8, §7.10,
/// §7.11): the Manager plus Member Channels, 14 bits.
///
/// Zero is a value the spec gives a meaning: when the Profile Destination is a
/// Group (address `0x7E`) or a Function Block (`0x7F`), the number of Channels is
/// the width of that Group or Function Block, and the field is sent as 0.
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

/// Whether a Profile is active (§7.3.2, §7.3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    /// Supported and currently enabled.
    Enabled,
    /// Supported but currently disabled.
    Disabled,
}

/// A list the wire cannot hold: a count is 14 bits (§7.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("{} Profile Ids do not fit a 14-bit count (at most {})", .len, List::MAX_LEN)]
pub struct ListError {
    /// The length refused.
    pub len: usize,
}

/// A list of Profile Ids of at most `MAX_LEN` Ids, the largest count a Reply to
/// Profile Inquiry carries.
///
/// See M2-101 §7.3, Table 18 (the lists of Profile IDs).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct List(Vec<id::Id>);

impl List {
    /// The longest list: the count is two 7-bit bytes.
    pub const MAX_LEN: usize = 0x3FFF;

    /// The list of `ids`, or `None` when it is longer than `MAX_LEN`.
    #[must_use]
    pub fn new(ids: Vec<id::Id>) -> Option<Self> {
        Self::try_from(ids).ok()
    }

    /// The Ids.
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

/// The two lists of a Reply to Profile Inquiry (§7.3): the Profiles supported and
/// currently enabled, and those supported but currently disabled.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lists {
    enabled: List,
    disabled: List,
}

impl Lists {
    /// The lists of the Profiles enabled and of those disabled.
    #[must_use]
    pub fn new(enabled: List, disabled: List) -> Self {
        Self { enabled, disabled }
    }

    /// Both lists empty: no Profiles reported (§7.13).
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// The Profiles currently enabled.
    #[must_use]
    pub fn enabled(&self) -> &[id::Id] {
        self.enabled.as_slice()
    }

    /// The Profiles supported and currently disabled.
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

/// A Profile Specific Data message (§7.12, Table 28): the addressing, the
/// Profile and the data the Profile's specification defines.
///
/// A message to the Broadcast MUID is at most 512 bytes, `F0` and `F7`
/// included, so the buffers of every receiver on the connection hold it
/// (§7.12; §3.3.3). The message has no chunking of its own (a Profile that
/// defines one cuts its data into several messages), so [`new`](Self::new)
/// refuses a larger one. A receiver reads the message whatever its size, as a
/// sender's mistake is not a reason to drop data.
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
    /// The most bytes of data a message to the Broadcast MUID carries: 512 less
    /// the 24 that are not data (`F0`, the 13-byte preamble, the Profile Id, the
    /// 4-byte length and `F7`).
    pub const BROADCAST_MAX_DATA: usize = 512 - 24;

    /// Creates the message that sends `data` for `profile` from `header` to `destination`.
    ///
    /// Returns `None` if `destination` is the Broadcast MUID and `data` is longer than
    /// [`BROADCAST_MAX_DATA`](Self::BROADCAST_MAX_DATA) bytes.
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

    /// The addressing preamble; its Device ID is the address.
    #[must_use]
    pub fn header(&self) -> Header {
        self.header
    }

    /// To one device, or to all.
    #[must_use]
    pub fn destination(&self) -> header::Destination {
        self.destination
    }

    /// The Profile.
    #[must_use]
    pub fn profile(&self) -> id::Id {
        self.profile
    }

    /// The data.
    #[must_use]
    pub fn data(&self) -> &SevenBitData<U28> {
        &self.data
    }
}

/// Where a Set Profile On, Profile Enabled or Profile Disabled is aimed, and how
/// many Channels it names (§7.8, §7.10, §7.11).
///
/// For a Profile Destination of address 0x7E or 0x7F the number of Channels is
/// the width of the Group or Function Block, and the Number of Channels field
/// is 0x0000: so only a Channel has a count to give, and a Group or Function
/// Block has none to get wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    /// A Channel, the Manager Channel of a multi-Channel Profile, and the total
    /// number of Channels: requested by a Set Profile On (M2-102 §2.5.1: no
    /// more than the peer's declared maximum), enabled or disabled by a report.
    Channel {
        /// The Channel.
        channel: MidiChannel,
        /// The Manager plus Member Channels.
        channels: NumberOfChannels,
    },
    /// The whole Group (`0x7E`).
    Group,
    /// The whole Function Block (`0x7F`).
    FunctionBlock,
}

impl Destination {
    /// The Device ID the message goes to.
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

    /// The Number of Channels field.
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
