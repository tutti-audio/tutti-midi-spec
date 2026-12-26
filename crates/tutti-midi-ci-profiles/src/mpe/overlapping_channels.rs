//! Reading the zones another device has on, and refusing zones that share a Channel (M2-120 section
//! 3.4).
//!
//! [`OverlappingChannels`] implements the
//! [`Rule`](tutti_midi_ci::profile_configuration::rule::Rule) that a device asks before it turns an
//! MPE Profile on. [`enabled_zones`] skips an entry that is not a valid zone, which suits live
//! input. [`strict_enabled_zones`] returns an error for it, for when you must refuse a device you
//! cannot understand.

use alloc::vec::Vec;
use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;
use tutti_midi_ci::profile_configuration::rule as ci_profile_rule;
use tutti_midi1::MidiChannel;
use tutti_mpe::profile;

use crate::common::Profile;
use crate::mpe::{self, ZoneSet};

/// The MPE Profile zones that a [`tutti_midi_ci::profile_configuration::initiator::Table`] has
/// enabled, and the ones left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct EnabledZones {
    /// The zones kept together, or `None` with no zone.
    pub zones: Option<ZoneSet<profile::Zone>>,
    /// Each zone left out, as the overlap with the zone kept that refused it.
    pub refused: Vec<mpe::OverlapError>,
}

/// The zone of the MPE Profile enabled on `manager` for `count` Channels, if it is one: two
/// Channels at least, and the zone ends by Channel 16.
fn zone(manager: MidiChannel, count: ci_profile::NumberOfChannels) -> Option<profile::Zone> {
    mpe::zone_from_number_of_channels(manager, count)
}

/// The zones of `zones`, in order, kept together; one that shares a Channel with the zones kept
/// is left out and listed in [`refused`](EnabledZones::refused).
fn kept_together(zones: impl IntoIterator<Item = profile::Zone>) -> EnabledZones {
    let mut found = EnabledZones::default();
    for zone in zones {
        found.zones = match found.zones {
            None => Some(ZoneSet::single(zone)),
            Some(kept) => match kept.with(zone) {
                Ok(joined) => Some(joined),
                Err(overlap) => {
                    found.refused.push(overlap);
                    Some(kept)
                }
            },
        };
    }
    found
}

/// The zone the MPE Profile has enabled on each Channel address of `table` that has one, lowest
/// Manager first.
fn zones_by_manager(
    table: &ci_profile_initiator::Table,
) -> impl Iterator<Item = (MidiChannel, profile::Zone)> + '_ {
    table.addresses().filter_map(|address| {
        let DeviceId::Channel(manager) = address else {
            return None;
        };
        let entry = table.get(address, mpe::Zone::PROFILE_ID)?;
        let count = (entry.state() == ci_profile::State::Enabled)
            .then(|| entry.channels())
            .flatten()?;
        Some((manager, zone(manager, count)?))
    })
}

/// Returns the zones of the MPE Profile (M2-120) enabled in `table`, lowest Manager first: one per
/// Channel the Profile is enabled on, with the Number of Channels its Enabled Report gave. A
/// Profile enabled without a count (a Version 1 peer sends none), or with one that makes no zone
/// (fewer than two Channels, or past Channel 16), is not a zone, and a zone sharing a Channel with
/// a lower one is left out (section 3.4) and listed in [`refused`](EnabledZones::refused).
///
/// This is the lenient reading, for a program that follows the zones a peer enabled and skips the
/// rest, as live input does. A program that must refuse a peer whose Profiles make no zone
/// wants [`strict_enabled_zones`].
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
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
/// use tutti_midi_ci_profiles::common::Profile as _;
/// use tutti_midi_ci_profiles::mpe::{self, enabled_zones};
/// use tutti_midi1::MidiChannel;
///
/// // A peer that reports the Profile enabled for one Channel makes no zone (a zone has two
/// // Channels at least), so the lenient reading leaves it out.
/// let address = DeviceId::Channel(MidiChannel::new(0).unwrap());
/// let table = profile_table(address, mpe::Zone::PROFILE_ID, true);
/// assert_eq!(enabled_zones(&table).zones, None);
/// ```
#[must_use]
pub fn enabled_zones(table: &ci_profile_initiator::Table) -> EnabledZones {
    kept_together(zones_by_manager(table).map(|(_, zone)| zone))
}

/// Why the MPE Profiles enabled in a [`tutti_midi_ci::profile_configuration::initiator::Table`] are
/// not a set of zones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum TableError {
    /// The Profile is enabled on an address that is no Channel: a zone is on a Manager Channel
    /// (M2-120 section 3.1).
    #[error("the MPE Profile is enabled on {0:?}, which is not a Channel")]
    NotOnChannel(DeviceId),
    /// The Profile is enabled on a Channel with no Number of Channels reported (a Version 1 peer
    /// sends none).
    #[error("the MPE Profile on {0:?} reported no Number of Channels")]
    ChannelsUnknown(MidiChannel),
    /// The Profile is enabled for a count of Channels that makes no zone: fewer than two, or past
    /// Channel 16.
    #[error("{channels:?} Channels from {manager:?} make no MPE zone")]
    NotAZone {
        /// The Manager Channel the Profile is enabled on.
        manager: MidiChannel,
        /// The count the Enabled Report gave.
        channels: ci_profile::NumberOfChannels,
    },
    /// Two enabled zones share a Channel (M2-120 section 3.4).
    #[error(transparent)]
    Overlap(#[from] mpe::OverlapError),
}

/// Returns the zones of the MPE Profile (M2-120) enabled in `table`, strictly: an enabled Profile
/// that makes no zone, or shares a Channel with another, is an error rather than skipped. The
/// result is `None` when the Profile is enabled nowhere. A program that must know the peer is
/// understood wants this reading; [`enabled_zones`] is the lenient one.
///
/// # Errors
///
/// [`TableError`] for the first enabled Profile that is no zone of the set.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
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
/// use tutti_midi_ci_profiles::common::Profile as _;
/// use tutti_midi_ci_profiles::mpe::{self, TableError, strict_enabled_zones};
/// use tutti_midi1::MidiChannel;
///
/// let manager = MidiChannel::new(0).unwrap();
/// let table = profile_table(DeviceId::Channel(manager), mpe::Zone::PROFILE_ID, true);
/// // One Channel is no zone, which the strict reading reports.
/// assert!(matches!(
///     strict_enabled_zones(&table),
///     Err(TableError::NotAZone { manager: m, .. }) if m == manager
/// ));
/// ```
pub fn strict_enabled_zones(
    table: &ci_profile_initiator::Table,
) -> Result<Option<ZoneSet<profile::Zone>>, TableError> {
    let mut zones: Option<ZoneSet<profile::Zone>> = None;
    for address in table.addresses() {
        let Some(entry) = table.get(address, mpe::Zone::PROFILE_ID) else {
            continue;
        };
        if entry.state() != ci_profile::State::Enabled {
            continue;
        }
        let DeviceId::Channel(manager) = address else {
            return Err(TableError::NotOnChannel(address));
        };
        let channels = entry
            .channels()
            .ok_or(TableError::ChannelsUnknown(manager))?;
        let span = zone(manager, channels).ok_or(TableError::NotAZone { manager, channels })?;
        zones = Some(match zones {
            None => ZoneSet::single(span),
            Some(kept) => kept.with(span)?,
        });
    }
    Ok(zones)
}

/// A [`tutti_midi_ci::profile_configuration::rule::Rule`] that refuses to enable an MPE zone that
/// overlaps another enabled zone, or that is not a zone (M2-120 §3.4). It admits every other
/// Profile.
///
/// This type has no fields; pass `OverlappingChannels` to a device's `profile_rule`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OverlappingChannels;

impl ci_profile_rule::Rule for OverlappingChannels {
    fn admit(
        &self,
        enabled: &ci_profile_initiator::Table,
        address: DeviceId,
        profile: id::Id,
        channels: ci_profile::NumberOfChannels,
    ) -> ci_profile_rule::Admission {
        let (mpe::Zone::PROFILE_ID, DeviceId::Channel(manager)) = (profile, address) else {
            return ci_profile_rule::Admission::Admit;
        };
        let Some(candidate) = zone(manager, channels) else {
            return ci_profile_rule::Admission::Refuse;
        };
        let mut zones: Vec<_> = zones_by_manager(enabled)
            .filter(|(other, _)| *other != manager)
            .collect();
        zones.push((manager, candidate));
        zones.sort_by_key(|(at, _)| at.get());
        // Only a refusal of this manager's zone blocks it.
        let blocked = kept_together(zones.into_iter().map(|(_, zone)| zone))
            .refused
            .iter()
            .any(|o| {
                o.existing.manager_channel() == manager || o.added.manager_channel() == manager
            });
        if blocked {
            ci_profile_rule::Admission::Refuse
        } else {
            ci_profile_rule::Admission::Admit
        }
    }
}

#[cfg(test)]
mod tests;
