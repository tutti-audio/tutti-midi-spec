//! The values of Profile Configuration (M2-101 §7, M2-102 §2): a Profile Id, the
//! number of Channels a Profile uses, the two lists of a Reply to Profile Inquiry,
//! and the Inquiry Target and data of the Details messages.
//!
//! The messages themselves are [`message::Message`](crate::message::Message)'s variants; the
//! Initiator's state over them is [`profile_initiator::Initiator`](crate::profile_initiator::Initiator).
//!
//! Each message's destination follows its table in M2-101 §7. The four reports
//! (Added, Removed, Enabled, Disabled) always go to the Broadcast MUID and carry
//! no `destination`; the Inquiry, the Reply, Set On, Set Off and the two Details messages
//! go to one MUID; Profile Specific Data carries a [`Destination`],
//! since §7.12 allows the Broadcast MUID only where the Profile defines it. A
//! message of the wrong kind decodes to an [`Unread`](super::Unread) with
//! [`WrongDestination`](super::UnreadReason::WrongDestination). A device using Message Format
//! Version 1 sends no Number of Channels field, so `channels` is `None` for its messages
//! (M2-101 §5.3).
//!
//! [`ProfileId::from_bytes`] refuses what [`ProfileId::to_bytes`] could not give
//! back, a one-byte id followed by a non-zero byte (§7.3.1 fills the rest
//! with zeroes), and a manufacturer Profile cannot carry the id `7E`, which would
//! read back as a Standard Profile. [`List`] holds at most 16383 Profiles
//! per list, the most two 7-bit bytes can count, so a Reply it builds is always
//! writable.

use tutti_ump::sysex7;
use tutti_units::Unit;

use tutti_midi1::data_types::U28;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::function_block::MidiCiVersion;

use {
    super::{CI_VERSION, Destination, SevenBitData, encode_preamble, read},
    crate::{
        header::{DeviceId, Header},
        payload::Payload,
    },
};

/// The sub-ID#2 byte of the Profile Inquiry message, `0x20` (M2-101 §7.2). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROFILE_INQUIRY: U7 = U7::new(0x20).unwrap();
/// The sub-ID#2 byte of the Reply to Profile Inquiry message, `0x21` (M2-101 §7.3). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROFILE_REPLY: U7 = U7::new(0x21).unwrap();
/// The sub-ID#2 byte of the Set Profile On message, `0x22` (M2-101 §7.8). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_SET_PROFILE_ON: U7 = U7::new(0x22).unwrap();
/// The sub-ID#2 byte of the Set Profile Off message, `0x23` (M2-101 §7.9). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_SET_PROFILE_OFF: U7 = U7::new(0x23).unwrap();
/// The sub-ID#2 byte of the Profile Enabled Report message, `0x24` (M2-101 §7.10). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROFILE_ENABLED: U7 = U7::new(0x24).unwrap();
/// The sub-ID#2 byte of the Profile Disabled Report message, `0x25` (M2-101 §7.11). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROFILE_DISABLED: U7 = U7::new(0x25).unwrap();
/// The sub-ID#2 byte of the Profile Added Report message, `0x26` (M2-101 §7.4). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROFILE_ADDED: U7 = U7::new(0x26).unwrap();
/// The sub-ID#2 byte of the Profile Removed Report message, `0x27` (M2-101 §7.5). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROFILE_REMOVED: U7 = U7::new(0x27).unwrap();
/// The sub-ID#2 byte of the Profile Details Inquiry message, `0x28` (M2-101 §7.6). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROFILE_DETAILS_INQUIRY: U7 = U7::new(0x28).unwrap();
/// The sub-ID#2 byte of the Reply to Profile Details Inquiry message, `0x29` (M2-101 §7.7). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROFILE_DETAILS_REPLY: U7 = U7::new(0x29).unwrap();
/// The sub-ID#2 byte of the Profile Specific Data message, `0x2F` (M2-101 §7.12). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROFILE_SPECIFIC_DATA: U7 = U7::new(0x2F).unwrap();

/// The first Profile Id byte of a Standard Defined Profile (§7.3.1).
const STANDARD_BYTE: u8 = 0x7E;

/// A Standard Defined Profile's Id (M2-102 §2.2, Table 5): the Profile Number
/// Bank, Profile Number, Profile Version and Profile Level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StandardProfile {
    bank: U7,
    number: U7,
    version: U7,
    level: U7,
}

impl StandardProfile {
    /// Creates a Standard Defined Profile Id from its four bytes. Every combination is
    /// accepted; what each means is defined by the Profile's own specification. `level` is
    /// the Profile Level defined by that specification (M2-102 §3.2).
    #[must_use]
    pub const fn new(bank: U7, number: U7, version: U7, level: U7) -> Self {
        Self {
            bank,
            number,
            version,
            level,
        }
    }

    /// The Profile Number Bank (byte 2).
    #[must_use]
    pub const fn bank(self) -> U7 {
        self.bank
    }

    /// The Profile Number (byte 3).
    #[must_use]
    pub const fn number(self) -> U7 {
        self.number
    }

    /// The Profile Version (byte 4).
    #[must_use]
    pub const fn version(self) -> U7 {
        self.version
    }

    /// The Profile Level (byte 5).
    #[must_use]
    pub const fn level(self) -> U7 {
        self.level
    }

    /// The Level a Set Profile On names to ask for the highest one the receiver
    /// offers: `0x7F`, "Highest Possible" (M2-102 §3.2, Table 13).
    pub const HIGHEST_POSSIBLE_LEVEL: U7 = U7::new(0x7F).unwrap();

    /// Returns this Profile with its Level set to [`HIGHEST_POSSIBLE_LEVEL`](Self::HIGHEST_POSSIBLE_LEVEL), so
    /// that a Set Profile On naming it asks for the highest Level the receiver supports.
    #[must_use]
    pub const fn with_highest_possible_level(self) -> Self {
        Self::new(
            self.bank,
            self.number,
            self.version,
            Self::HIGHEST_POSSIBLE_LEVEL,
        )
    }

    /// Returns `true` if this names "Highest Possible" (Level `0x7F`) and not one Level.
    #[must_use]
    pub const fn is_highest_possible_level(self) -> bool {
        self.level.get() == Self::HIGHEST_POSSIBLE_LEVEL.get()
    }
}

/// A manufacturer's own Profile (M2-101 §7.3.1, Table 19): its System Exclusive
/// id in bytes 1 to 3 and `Manufacturer Specific Info` in bytes 4 and 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManufacturerProfile {
    manufacturer: ManufacturerId,
    info: [U7; 2],
}

impl ManufacturerProfile {
    /// A manufacturer's Profile, or `None` for the id `7E`: a first byte of `0x7E`
    /// is a Standard Defined Profile, so a manufacturer with that id could not be
    /// read back.
    #[must_use]
    pub fn new(manufacturer: ManufacturerId, info: [U7; 2]) -> Option<Self> {
        (manufacturer != ManufacturerId::UNIVERSAL_NON_REAL_TIME)
            .then_some(Self { manufacturer, info })
    }

    /// The manufacturer's System Exclusive id.
    #[must_use]
    pub const fn manufacturer(self) -> ManufacturerId {
        self.manufacturer
    }

    /// The two bytes of `Manufacturer Specific Info`: up to 16384 different
    /// Manufacturer Profile numbers.
    #[must_use]
    pub const fn info(self) -> [U7; 2] {
        self.info
    }
}

/// A Profile Id, five bytes (M2-101 §7.3.1): a Standard Defined Profile (first
/// byte `0x7E`) or a manufacturer's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProfileId {
    /// Adopted by AMEI and MA.
    Standard(StandardProfile),
    /// A manufacturer's own.
    Manufacturer(ManufacturerProfile),
}

impl ProfileId {
    /// Returns `true` if a Set Profile On naming `self` is satisfied by enabling `other`: `other` is
    /// `self`, or `self` asks for the highest Level (Level `0x7F`, M2-102 Table
    /// 13) and `other` is a Level of the same Standard Defined Profile (bank,
    /// number and version).
    #[must_use]
    pub fn is_met_by(self, other: Self) -> bool {
        match (self, other) {
            (Self::Standard(requested), Self::Standard(level))
                if requested.is_highest_possible_level() =>
            {
                requested.bank == level.bank
                    && requested.number == level.number
                    && requested.version == level.version
            }
            _ => self == other,
        }
    }

    /// The five wire bytes.
    #[must_use]
    pub fn to_bytes(self) -> [u8; 5] {
        match self {
            Self::Standard(p) => [
                STANDARD_BYTE,
                p.bank.get(),
                p.number.get(),
                p.version.get(),
                p.level.get(),
            ],
            Self::Manufacturer(p) => {
                let [a, b, c] = p.manufacturer.to_bytes().map(U7::get);
                [a, b, c, p.info[0].get(), p.info[1].get()]
            }
        }
    }

    /// The Profile Id of five wire bytes, or `None` for a byte with its top bit
    /// set, or a manufacturer id that is not one (a one-byte id is followed by
    /// two zeroes, §7.3.1).
    #[must_use]
    pub fn from_bytes(bytes: [u8; 5]) -> Option<Self> {
        let [a, b, c, d, e] = bytes.map(U7::new);
        let (a, b, c, d, e) = (a?, b?, c?, d?, e?);
        if a.get() == STANDARD_BYTE {
            return Some(Self::Standard(StandardProfile::new(b, c, d, e)));
        }
        let manufacturer = ManufacturerId::try_from([a, b, c]).ok()?;
        Some(Self::Manufacturer(ManufacturerProfile::new(
            manufacturer,
            [d, e],
        )?))
    }
}

/// The number of Channels a Profile uses or is requested to use (§7.8, §7.10,
/// §7.11): the Manager plus Member Channels, 14 bits.
///
/// Zero is a value the spec gives a meaning: when the Profile Destination is a
/// Group (address `0x7E`) or a Function Block (`0x7F`), the number of Channels is
/// the width of that Group or Function Block, and the field is sent as 0.
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(what = "a 14-bit Channel count", valid = |raw| raw <= 0x3FFF))]
pub struct Channels(u16);

impl Channels {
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

impl From<U14> for Channels {
    /// The field's 14 bits are every count.
    fn from(wire: U14) -> Self {
        Self::new(wire.get()).unwrap()
    }
}

impl From<Channels> for U14 {
    fn from(channels: Channels) -> Self {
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct List(Vec<ProfileId>);

impl List {
    /// The longest list: the count is two 7-bit bytes.
    pub const MAX_LEN: usize = 0x3FFF;

    /// The list of `ids`, or `None` when it is longer than `MAX_LEN`.
    #[must_use]
    pub fn new(ids: Vec<ProfileId>) -> Option<Self> {
        Self::try_from(ids).ok()
    }

    /// The Ids.
    #[must_use]
    pub fn as_slice(&self) -> &[ProfileId] {
        &self.0
    }
}

impl<'a> IntoIterator for &'a List {
    type Item = &'a ProfileId;
    type IntoIter = core::slice::Iter<'a, ProfileId>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl TryFrom<Vec<ProfileId>> for List {
    type Error = ListError;

    fn try_from(ids: Vec<ProfileId>) -> Result<Self, ListError> {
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
    pub fn enabled(&self) -> &[ProfileId] {
        self.enabled.as_slice()
    }

    /// The Profiles supported and currently disabled.
    #[must_use]
    pub fn disabled(&self) -> &[ProfileId] {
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

/// The Inquiry Target of the Details messages (§7.6.1): `0x00` to `0x3F` is
/// Registered Target Data, `0x40` to `0x7F` Profile Specific Target Data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InquiryTarget(U7);

impl InquiryTarget {
    /// `Number of MIDI Channels`, the one Registered Target of M2-102 §2.5.1.
    pub const NUMBER_OF_CHANNELS: Self = Self(U7::MIN);

    /// A target: any 7-bit value is one.
    #[must_use]
    pub const fn new(raw: U7) -> Self {
        Self(raw)
    }

    /// The target byte.
    #[must_use]
    pub const fn get(self) -> U7 {
        self.0
    }

    /// Whether it is Registered Target Data (`0x00` to `0x3F`), whose format is
    /// the same for every Profile.
    #[must_use]
    pub const fn is_registered(self) -> bool {
        self.0.get() < 0x40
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
    destination: Destination,
    profile: ProfileId,
    data: SevenBitData<U28>,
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
        destination: Destination,
        profile: ProfileId,
        data: SevenBitData<U28>,
    ) -> Option<Self> {
        if destination == Destination::Broadcast && data.as_bytes().len() > Self::BROADCAST_MAX_DATA
        {
            return None;
        }
        Some(Self::read(header, destination, profile, data))
    }

    /// The message as it was received, whatever its size.
    pub(super) fn read(
        header: Header,
        destination: Destination,
        profile: ProfileId,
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
    pub fn destination(&self) -> Destination {
        self.destination
    }

    /// The Profile.
    #[must_use]
    pub fn profile(&self) -> ProfileId {
        self.profile
    }

    /// The data.
    #[must_use]
    pub fn data(&self) -> &SevenBitData<U28> {
        &self.data
    }
}

/// The Registered Target Data `Number of MIDI Channels` (M2-102 §2.5.1, Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChannelsDetail {
    /// The number of Channels currently in use by this Profile, 0 when it is
    /// not enabled.
    pub in_use: Channels,
    /// The maximum number of Channels available for use by this Profile.
    pub max: Channels,
}

impl ChannelsDetail {
    /// The data of a reply to [`InquiryTarget::NUMBER_OF_CHANNELS`]: length 4.
    #[must_use]
    pub fn to_data(self) -> SevenBitData<U14> {
        let (in_use, max) = (U14::from(self.in_use), U14::from(self.max));
        SevenBitData::from([in_use.lsb(), in_use.msb(), max.lsb(), max.msb()])
    }
}

impl SevenBitData<U14> {
    /// The data read as [`ChannelsDetail`], or `None` when it is not four bytes.
    /// It means that only for a reply to [`InquiryTarget::NUMBER_OF_CHANNELS`].
    #[must_use]
    pub fn as_channels(&self) -> Option<ChannelsDetail> {
        let [a, b, c, d] = self.as_bytes()[..] else {
            return None;
        };
        // The bytes are 7-bit: `SevenBitData::<U14>::try_from` refused any other.
        let count = |lsb: u8, msb: u8| U14::from_le_bytes([lsb, msb]).map(Channels::from);
        Some(ChannelsDetail {
            in_use: count(a, b)?,
            max: count(c, d)?,
        })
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
pub enum Target {
    /// A Channel, the Manager Channel of a multi-Channel Profile, and the total
    /// number of Channels: requested by a Set Profile On (M2-102 §2.5.1: no
    /// more than the peer's declared maximum), enabled or disabled by a report.
    Channel {
        /// The Channel.
        channel: MidiChannel,
        /// The Manager plus Member Channels.
        channels: Channels,
    },
    /// The whole Group (`0x7E`).
    Group,
    /// The whole Function Block (`0x7F`).
    FunctionBlock,
}

impl Target {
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
    pub(crate) const fn from_wire(address: DeviceId, channels: Channels) -> Result<Self, u16> {
        match address {
            DeviceId::Group | DeviceId::FunctionBlock if !channels.is_by_address() => {
                Err(channels.get())
            }
            _ => Ok(Self::at(address, channels)),
        }
    }

    /// The target at `address`; `channels` is the count of a Channel and is
    /// dropped for a Group or Function Block, which have none.
    pub(crate) const fn at(address: DeviceId, channels: Channels) -> Self {
        match address {
            DeviceId::Channel(channel) => Self::Channel { channel, channels },
            DeviceId::Group => Self::Group,
            DeviceId::FunctionBlock => Self::FunctionBlock,
        }
    }

    /// The Number of Channels field.
    #[must_use]
    pub const fn channels(self) -> Channels {
        match self {
            Self::Channel { channels, .. } => channels,
            Self::Group | Self::FunctionBlock => Channels::BY_ADDRESS,
        }
    }
}

/// Whether a Message Format Version has the Number of Channels field of Set Profile On,
/// Profile Enabled and Profile Disabled (§7.8, §7.10, §7.11): `0x02` and later.
pub(crate) const fn has_channels(ci_version: MidiCiVersion) -> bool {
    ci_version.get() >= 2
}

/// Appends the body of a Set Profile On, Profile Enabled or Profile Disabled: the
/// Profile Id, and the Number of Channels when `ci_version` has the field. A Group or
/// Function Block address writes 0, the one count it can carry; a Channel without a
/// count writes 0 too.
pub(crate) fn encode_counted_body(
    device_id: DeviceId,
    ci_version: MidiCiVersion,
    profile: ProfileId,
    channels: Option<Channels>,
    out: &mut impl Extend<u8>,
) {
    out.extend(profile.to_bytes());
    if has_channels(ci_version) {
        let count = Target::at(device_id, channels.unwrap_or(Channels::BY_ADDRESS)).channels();
        out.extend(U14::from(count).to_le_bytes());
    }
}

/// A Set Profile On message without MUIDs, as stored in a MIDI Clip File (M2-116 section
/// 6.2): its Source and Destination MUIDs are both Broadcast.
///
/// This is not the same type as [`profile_configuration::SetProfileOn`](crate::profile_configuration::SetProfileOn),
/// the message sent between two MUIDs on a connection; this is the same message stored. The [`Target`] holds the Device ID
/// and the Number of Channels Requested together as §7.8's note asks: a Group
/// or Function Block address asks for 0 Channels, so only a Channel carries a
/// count.
///
/// ```
/// use tutti_midi_ci::profile::{Channels, SetProfileOn, Target};
/// use tutti_midi_ci::ProfileId;
/// use tutti_midi1::MidiChannel;
///
/// let on = SetProfileOn {
///     target: Target::Channel {
///         channel: MidiChannel::MIN,
///         channels: Channels::new(15).unwrap(),
///     },
///     profile: ProfileId::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap(),
/// };
/// assert_eq!(SetProfileOn::try_from(on.encode().payload()), Ok(on));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetProfileOn {
    /// Where the Profile is enabled, and how many Channels are requested.
    pub target: Target,
    /// The Profile to enable.
    pub profile: ProfileId,
}

/// Why bytes are not a [`SetProfileOn`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SetProfileOnError {
    /// The payload is not a Set Profile On message: the bytes are not `7E <device> 0D 22`
    /// and a preamble, or are too short for one.
    #[error("not a MIDI-CI Set Profile On")]
    NotSetProfileOn,
    /// The Message Format Version byte is 0 or has a reserved bit set.
    #[error("{0:#04x} is not a MIDI-CI Message Format Version")]
    Version(u8),
    /// The Device ID is a reserved value (`10` to `7D`).
    #[error("{0:#04x} is not a MIDI-CI Device ID (reserved)")]
    DeviceId(u8),
    /// The Profile Id or the Number of Channels Requested is not one (a byte
    /// with its top bit set, or a manufacturer id that is not one).
    #[error("the Profile Id or Number of Channels of a Set Profile On is not one")]
    Body,
    /// A Group or Function Block address with a Number of Channels other than 0
    /// (§7.8's note).
    #[error("a Set Profile On to the Group or Function Block asks for {0} Channels, not 0")]
    ChannelsForBlock(u16),
}

impl TryFrom<sysex7::Payload<'_>> for SetProfileOn {
    type Error = SetProfileOnError;

    /// Reads a Set Profile On from a MIDI-CI payload. The MUIDs are not read: whatever they
    /// are, the message is a request for the Profile. A Message Format Version 1 message has
    /// no Number of Channels field and asks for 0.
    ///
    /// # Errors
    ///
    /// Returns a [`SetProfileOnError`] naming the first thing that is wrong: the payload is
    /// not a Set Profile On, its version or Device ID is invalid, its body cannot be read,
    /// or a Group or Function Block address asks for a Channel count other than 0.
    fn try_from(payload: sysex7::Payload<'_>) -> Result<Self, SetProfileOnError> {
        let Some((preamble, body)) = read::preamble(payload) else {
            return Err(SetProfileOnError::NotSetProfileOn);
        };
        if preamble.sub_id2 != SUB_ID2_SET_PROFILE_ON {
            return Err(SetProfileOnError::NotSetProfileOn);
        }
        MidiCiVersion::new(preamble.version).ok_or(SetProfileOnError::Version(preamble.version))?;
        let device_id = DeviceId::new(preamble.device_id)
            .ok_or(SetProfileOnError::DeviceId(preamble.device_id))?;
        let (profile, channels) =
            read::profile_with_count_body(body).ok_or(SetProfileOnError::Body)?;
        let target =
            Target::from_wire(device_id, channels).map_err(SetProfileOnError::ChannelsForBlock)?;
        Ok(Self { target, profile })
    }
}

impl SetProfileOn {
    /// The CI payload, as [`message::Message::encode`](crate::message::Message::encode)
    /// gives one: Message Format Version [`CI_VERSION`], both MUIDs Broadcast.
    #[must_use]
    pub fn encode(self) -> Payload {
        let mut out = Vec::new();
        encode_preamble(
            self.target.address(),
            SUB_ID2_SET_PROFILE_ON,
            CI_VERSION,
            Destination::Broadcast.to_le_bytes(),
            Destination::Broadcast,
            &mut out,
        );
        encode_counted_body(
            self.target.address(),
            CI_VERSION,
            self.profile,
            Some(self.target.channels()),
            &mut out,
        );
        Payload::new(out)
    }
}

#[cfg(test)]
mod tests;
