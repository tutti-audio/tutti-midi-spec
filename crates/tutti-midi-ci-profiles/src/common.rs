//! Asking whether another device has a Profile switched on.
//!
//! A *Profile* is an agreed set of rules for how a device reacts to MIDI, such as "these knobs set
//! the organ's drawbars". Each has a *Profile Id*, a short code (M2-102 section 2.2): a bank, a
//! number, a version and a level. Every Profile here is version 1.
//!
//! A Profile with one level is a [`Profile`]: its type holds the Id. One with several levels
//! (Default Control Change Mapping, Drawbar Organ, Default Drum Note Map) is a [`Levels`]: a level
//! is a value of an enum, and each level has its own Id.

use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;
use tutti_midi1::{MidiChannel, U7};

/// The Profile Version of every Profile Id here (Table 4 of each Profile's specification).
const VERSION_ONE: U7 = U7::new(0x01).unwrap();

/// The Level of a Profile that defines one (Table 4 of its specification).
const LEVEL_ONE: U7 = U7::new(0x01).unwrap();

/// The Version 1 Profile Id of `bank` and `number` at `level`.
pub(crate) const fn standard(bank: U7, number: U7, level: U7) -> id::Id {
    id::Id::Standard(id::StandardDefined::new(bank, number, VERSION_ONE, level))
}

/// The Version 1, Level 1 Profile Id of `bank` and `number`.
pub(crate) const fn level_one(bank: U7, number: U7) -> id::Id {
    standard(bank, number, LEVEL_ONE)
}

/// Whether `profile` is enabled at `address` in `table`.
fn is_enabled(table: &ci_profile_initiator::Table, address: DeviceId, profile: id::Id) -> bool {
    table
        .get(address, profile)
        .is_some_and(|entry| entry.state() == ci_profile::State::Enabled)
}

/// A Profile with a single Profile Id (M2-102 section 2.2, Table 5).
///
/// [`PROFILE_ID`](Self::PROFILE_ID) is that Id. [`is_enabled_on`](Self::is_enabled_on) says whether
/// another device has the Profile switched on. It reads the
/// [`Table`](tutti_midi_ci::profile_configuration::initiator::Table) that the asking side keeps of
/// what the other side reported.
///
/// # Examples
///
/// ```
/// # use tutti_midi_ci::header::Header;
/// # use tutti_midi_ci::profile_configuration::initiator::Initiator;
/// # use tutti_midi_ci::profile_configuration::initiator::Table;
/// # use tutti_midi_ci::message::Decoded;
/// # use tutti_midi_ci::Muid;
/// # use tutti_midi_ci::profile_configuration::id::Id;
/// # use tutti_midi_ci::message::Message;
/// # use tutti_midi_ci::profile_configuration::NumberOfChannels;
/// # use tutti_midi_ci::profile_configuration::EnabledReport;
/// # use tutti_midi_ci::profile_configuration::Message as ConfigurationMessage;
/// # use tutti_ump::Instant;
/// # // The table an Initiator keeps after the peer reports `profile` enabled at `address`.
/// # fn profile_table(address: tutti_midi_ci::header::DeviceId, profile: Id, _enabled: bool) -> Table {
/// #     let (own, peer) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
/// #     let now = Instant::from_micros(0);
/// #     let mut initiator = Initiator::new(own, peer, std::time::Duration::from_secs(1), now, &mut Vec::new());
/// #     let mut header = Header::new(peer);
/// #     header.device_id = address;
/// #     let report = EnabledReport { header, profile, channels: Some(NumberOfChannels::new(1).unwrap()) };
/// #     let message = Message::ProfileConfiguration(ConfigurationMessage::EnabledReport(report));
/// #     initiator.on_message(&Decoded::Message(message), now, &mut Vec::new());
/// #     initiator.table().clone()
/// # }
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci_profiles::common::Profile as _;
/// use tutti_midi_ci_profiles::rotary_speaker::Profile;
/// use tutti_midi1::MidiChannel;
///
/// let channel = MidiChannel::new(2).unwrap();
/// let table = profile_table(DeviceId::Channel(channel), Profile::PROFILE_ID, true);
/// assert!(Profile::is_enabled_on(&table, channel));
/// assert!(!Profile::is_enabled_on(&table, MidiChannel::new(3).unwrap()));
/// ```
pub trait Profile {
    /// The Profile Id (Table 4 of the Profile's specification).
    const PROFILE_ID: id::Id;

    /// Returns `true` if the peer that `table` describes has the Profile enabled at `address`.
    #[must_use]
    fn is_enabled_at(table: &ci_profile_initiator::Table, address: DeviceId) -> bool {
        is_enabled(table, address, Self::PROFILE_ID)
    }

    /// Returns `true` if the peer that `table` describes has the Profile enabled on `channel`.
    /// Only an entry at that Channel's address counts, not one at a Group or Function Block.
    #[must_use]
    fn is_enabled_on(table: &ci_profile_initiator::Table, channel: MidiChannel) -> bool {
        Self::is_enabled_at(table, DeviceId::Channel(channel))
    }
}

/// A Profile with several levels, each with its own Profile Id.
///
/// The level is the last byte of the Id (M2-102 section 3.2, Table 13 "Levels of Profile
/// Supported"). The level enums implement it, such as
/// [`default_control_change_mapping::Level`](crate::default_control_change_mapping::Level).
///
/// # Examples
///
/// ```
/// # use tutti_midi_ci::header::Header;
/// # use tutti_midi_ci::profile_configuration::initiator::Initiator;
/// # use tutti_midi_ci::profile_configuration::initiator::Table;
/// # use tutti_midi_ci::message::Decoded;
/// # use tutti_midi_ci::Muid;
/// # use tutti_midi_ci::profile_configuration::id::Id;
/// # use tutti_midi_ci::message::Message;
/// # use tutti_midi_ci::profile_configuration::NumberOfChannels;
/// # use tutti_midi_ci::profile_configuration::EnabledReport;
/// # use tutti_midi_ci::profile_configuration::Message as ConfigurationMessage;
/// # use tutti_ump::Instant;
/// # // The table an Initiator keeps after the peer reports `profile` enabled at `address`.
/// # fn profile_table(address: tutti_midi_ci::header::DeviceId, profile: Id, _enabled: bool) -> Table {
/// #     let (own, peer) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
/// #     let now = Instant::from_micros(0);
/// #     let mut initiator = Initiator::new(own, peer, std::time::Duration::from_secs(1), now, &mut Vec::new());
/// #     let mut header = Header::new(peer);
/// #     header.device_id = address;
/// #     let report = EnabledReport { header, profile, channels: Some(NumberOfChannels::new(1).unwrap()) };
/// #     let message = Message::ProfileConfiguration(ConfigurationMessage::EnabledReport(report));
/// #     initiator.on_message(&Decoded::Message(message), now, &mut Vec::new());
/// #     initiator.table().clone()
/// # }
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci_profiles::common::Levels;
/// use tutti_midi_ci_profiles::default_control_change_mapping::Level;
/// use tutti_midi1::MidiChannel;
///
/// let channel = MidiChannel::new(0).unwrap();
/// let level = Level::MeetsMinimumRequirements;
/// let table = profile_table(DeviceId::Channel(channel), level.profile_id(), true);
/// assert_eq!(Level::enabled_level_on(&table, channel), Some(level));
/// ```
pub trait Levels: Copy + Sized + 'static {
    /// Every Level, the most complete first.
    const LEVELS: &'static [Self];

    /// The Level that a Profile Id with Level byte `0x7F` ("Highest Possible") stands for, or
    /// `None` if the Profile gives that byte no meaning (M2-113 §2.2). It is `0x02` for the
    /// Drawbar Organ Profile (M2-121 §4.1) and `0x01` for the Default Drum Note Map (M2-125 §3.1).
    const HIGHEST_POSSIBLE: Option<Self> = None;

    /// The Profile Id of the Profile at this Level.
    #[must_use]
    fn profile_id(self) -> id::Id;

    /// Returns the second Id a Profile at this Level has, the one with Level byte `0x7F`, when
    /// [`HIGHEST_POSSIBLE`](Self::HIGHEST_POSSIBLE) is this Level, and `None` otherwise.
    #[must_use]
    fn highest_possible_profile_id(self) -> Option<id::Id> {
        let highest = Self::HIGHEST_POSSIBLE?;
        match (self.profile_id(), highest.profile_id()) {
            (id::Id::Standard(this), id::Id::Standard(top)) if this == top => {
                Some(id::Id::Standard(this.with_highest_possible_level()))
            }
            _ => None,
        }
    }

    /// Returns the Level that `profile` is an Id of, or `None` for any other Profile. The Id with
    /// Level byte `0x7F` is that of [`HIGHEST_POSSIBLE`](Self::HIGHEST_POSSIBLE).
    #[must_use]
    fn from_profile_id(profile: id::Id) -> Option<Self> {
        Self::LEVELS.iter().copied().find(|level| {
            level.profile_id() == profile || level.highest_possible_profile_id() == Some(profile)
        })
    }

    /// Returns the most complete Level of the Profile that the peer described by `table` has
    /// enabled at `address`, or `None` if no Level is enabled there.
    #[must_use]
    fn enabled_level_at(table: &ci_profile_initiator::Table, address: DeviceId) -> Option<Self> {
        Self::LEVELS.iter().copied().find(|level| {
            is_enabled(table, address, level.profile_id())
                || level
                    .highest_possible_profile_id()
                    .is_some_and(|id| is_enabled(table, address, id))
        })
    }

    /// Returns the most complete Level of the Profile that the peer described by `table` has
    /// enabled on `channel`, or `None` if no Level is enabled there.
    #[must_use]
    fn enabled_level_on(table: &ci_profile_initiator::Table, channel: MidiChannel) -> Option<Self> {
        Self::enabled_level_at(table, DeviceId::Channel(channel))
    }
}
