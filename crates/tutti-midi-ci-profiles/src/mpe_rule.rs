//! Reads the MPE zones a peer has enabled from its Profile table, and refuses an MPE zone that
//! shares a Channel with another (M2-120 §3.4).
//!
//! [`Rule`] implements [`tutti_midi_ci::profile_configuration::rule::Rule`]: a device asks it before enabling an
//! MPE Profile. [`mpe_zones`] skips an entry that is not a valid zone; [`strict_mpe_zones`]
//! returns an error for it. Use the first for live input, and the second when you must refuse a
//! peer you cannot interpret.

use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;
use tutti_midi_ci::profile_configuration::rule as ci_profile_rule;
use tutti_midi1::MidiChannel;
use tutti_mpe::profile;

use crate::{ZoneSet, common::Spec, mpe};

/// The MPE Profile zones that a [`tutti_midi_ci::profile_configuration::initiator::Table`] has enabled, and the ones left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnabledMpeZones {
    /// The zones held together, or `None` with no zone.
    pub zones: Option<ZoneSet<profile::Zone>>,
    /// Each zone left out, as the overlap with the zone held that refused it.
    pub refused: Vec<mpe::OverlapError>,
}

/// The zone of the MPE Profile enabled on `manager` for `count` Channels, if it is one: two
/// Channels at least, and the zone ends by Channel 16.
fn zone(manager: MidiChannel, count: ci_profile::NumberOfChannels) -> Option<profile::Zone> {
    mpe::from_number_of_channels(manager, count)
}

/// The zones of `zones`, in order, held together; one that shares a Channel with the zones held
/// is left out and listed in [`refused`](EnabledMpeZones::refused).
fn held_together(zones: impl IntoIterator<Item = profile::Zone>) -> EnabledMpeZones {
    let mut found = EnabledMpeZones::default();
    for zone in zones {
        found.zones = match found.zones {
            None => Some(ZoneSet::single(zone)),
            Some(held) => match held.with(zone) {
                Ok(joined) => Some(joined),
                Err(overlap) => {
                    found.refused.push(overlap);
                    Some(held)
                }
            },
        };
    }
    found
}

/// The zone the MPE Profile has enabled on each Channel address of `table` that has one, lowest
/// Manager first.
fn enabled_zones(
    table: &ci_profile_initiator::Table,
) -> impl Iterator<Item = (MidiChannel, profile::Zone)> + '_ {
    table.addresses().filter_map(|address| {
        let DeviceId::Channel(manager) = address else {
            return None;
        };
        let entry = table.get(address, mpe::Zone::PROFILE)?;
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
/// a lower one is left out (section 3.4) and listed in [`refused`](EnabledMpeZones::refused).
///
/// This is the lenient reading, for a program that follows the zones a peer enabled and skips the
/// rest, as live input does. A program that must refuse a peer whose Profiles make no zone
/// wants [`strict_mpe_zones`].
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
/// use tutti_midi_ci_profiles::common::Spec;
/// use tutti_midi_ci_profiles::{mpe, mpe_zones};
/// use tutti_midi1::MidiChannel;
///
/// // A peer that reports the Profile enabled for one Channel makes no zone (a zone has two
/// // Channels at least), so the lenient reading leaves it out.
/// let address = DeviceId::Channel(MidiChannel::new(0).unwrap());
/// let table = profile_table(address, mpe::Zone::PROFILE, true);
/// assert_eq!(mpe_zones(&table).zones, None);
/// ```
#[must_use]
pub fn mpe_zones(table: &ci_profile_initiator::Table) -> EnabledMpeZones {
    held_together(enabled_zones(table).map(|(_, zone)| zone))
}

/// Why the MPE Profiles enabled in a [`tutti_midi_ci::profile_configuration::initiator::Table`] are not a set of zones.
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
/// understood wants this reading; [`mpe_zones`] is the lenient one.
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
/// use tutti_midi_ci_profiles::common::Spec;
/// use tutti_midi_ci_profiles::mpe;
/// use tutti_midi_ci_profiles::mpe_rule::{TableError, strict_mpe_zones};
/// use tutti_midi1::MidiChannel;
///
/// let manager = MidiChannel::new(0).unwrap();
/// let table = profile_table(DeviceId::Channel(manager), mpe::Zone::PROFILE, true);
/// // One Channel is no zone, which the strict reading reports.
/// assert!(matches!(
///     strict_mpe_zones(&table),
///     Err(TableError::NotAZone { manager: m, .. }) if m == manager
/// ));
/// ```
pub fn strict_mpe_zones(
    table: &ci_profile_initiator::Table,
) -> Result<Option<ZoneSet<profile::Zone>>, TableError> {
    let mut zones: Option<ZoneSet<profile::Zone>> = None;
    for address in table.addresses() {
        let Some(entry) = table.get(address, mpe::Zone::PROFILE) else {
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
            Some(held) => held.with(span)?,
        });
    }
    Ok(zones)
}

/// A [`tutti_midi_ci::profile_configuration::rule::Rule`] that refuses to enable an MPE zone that overlaps
/// another enabled zone, or that is not a zone (M2-120 §3.4). It admits every other Profile.
///
/// This type has no fields; pass `Rule` to a device's `profile_rule`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rule;

impl ci_profile_rule::Rule for Rule {
    fn admit(
        &self,
        enabled: &ci_profile_initiator::Table,
        address: DeviceId,
        profile: id::Id,
        channels: ci_profile::NumberOfChannels,
    ) -> bool {
        let (mpe::Zone::PROFILE, DeviceId::Channel(manager)) = (profile, address) else {
            return true;
        };
        let Some(candidate) = zone(manager, channels) else {
            return false;
        };
        let mut zones: Vec<_> = enabled_zones(enabled)
            .filter(|(other, _)| *other != manager)
            .collect();
        zones.push((manager, candidate));
        zones.sort_by_key(|(at, _)| at.get());
        // Only a refusal of this manager's zone blocks it.
        !held_together(zones.into_iter().map(|(_, zone)| zone))
            .refused
            .iter()
            .any(|o| o.held.manager_channel() == manager || o.added.manager_channel() == manager)
    }
}

#[cfg(test)]
mod tests;
