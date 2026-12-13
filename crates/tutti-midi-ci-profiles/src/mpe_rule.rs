//! The MPE Profile's rule for the zones enabled together (M2-120 §3.4): they share no Channel.
//! [`Rule`] is the [`ci_profile_rule::Rule`] a device asks it with, and [`mpe_zones`] reads the
//! zones a [`ci_profile_initiator::Table`] has enabled.

use tutti_midi_ci::{
    ProfileId, header::DeviceId, profile as ci_profile, profile_initiator as ci_profile_initiator,
    profile_rule as ci_profile_rule,
};
use tutti_midi1::MidiChannel;

use crate::{
    ZoneSet,
    mpe::{self, ZoneSpan},
    profile::Spec,
};

/// The MPE Profile zones a [`ci_profile_initiator::Table`] has enabled, and the ones it left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnabledMpeZones {
    /// The zones held together, or `None` with no zone.
    pub zones: Option<ZoneSet<ZoneSpan>>,
    /// Each zone left out, as the overlap with the zone held that refused it.
    pub refused: Vec<mpe::OverlapError>,
}

/// The zone of the MPE Profile enabled on `manager` for `count` Channels, if it is one: two
/// Channels at least, and the zone ends by Channel 16.
fn zone(manager: MidiChannel, count: ci_profile::Channels) -> Option<ZoneSpan> {
    u8::try_from(count.get())
        .ok()
        .and_then(mpe::Channels::new)
        .and_then(|channels| ZoneSpan::new(manager, channels))
}

/// The zones of `zones`, in order, held together; one that shares a Channel with the zones held
/// is left out and listed in [`refused`](EnabledMpeZones::refused).
fn held_together(zones: impl IntoIterator<Item = ZoneSpan>) -> EnabledMpeZones {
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
) -> impl Iterator<Item = (MidiChannel, ZoneSpan)> + '_ {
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

/// The zones of the MPE Profile (M2-120) enabled in `table`, lowest Manager first: one per
/// Channel the Profile is enabled on, with the Number of Channels its Enabled Report gave. A
/// Profile enabled without a count (a Version 1 peer sends none), or with one that makes no zone
/// (fewer than two Channels, or past Channel 16), is not a zone, and a zone sharing a Channel with
/// a lower one is left out (section 3.4) and listed in [`refused`](EnabledMpeZones::refused).
///
/// This is the lenient reading, for a caller that follows the zones a peer enabled and skips the
/// rest (a live input). A caller that must refuse a peer whose Profiles make no zone (choosing
/// what to send to a Function Block) wants [`strict_mpe_zones`].
#[must_use]
pub fn mpe_zones(table: &ci_profile_initiator::Table) -> EnabledMpeZones {
    held_together(enabled_zones(table).map(|(_, zone)| zone))
}

/// Why a [`ci_profile_initiator::Table`]'s enabled MPE Profiles are not a set of zones.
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
        channels: ci_profile::Channels,
    },
    /// Two enabled zones share a Channel (M2-120 section 3.4).
    #[error(transparent)]
    Overlap(#[from] mpe::OverlapError),
}

/// The zones of the MPE Profile (M2-120) enabled in `table`, strictly: an enabled Profile that
/// makes no zone, or shares a Channel with another, is an error rather than skipped. `None` when
/// the Profile is enabled nowhere. A caller that must know the peer is understood wants this
/// reading; [`mpe_zones`] is the lenient one.
///
/// # Errors
///
/// [`TableError`] for the first enabled Profile that is no zone of the set.
pub fn strict_mpe_zones(
    table: &ci_profile_initiator::Table,
) -> Result<Option<ZoneSet<ZoneSpan>>, TableError> {
    let mut zones: Option<ZoneSet<ZoneSpan>> = None;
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

/// The rule that an MPE Profile zone is a zone and shares no Channel with another enabled one
/// (M2-120 §3.4). Any other Profile is admitted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rule;

impl ci_profile_rule::Rule for Rule {
    fn admit(
        &self,
        enabled: &ci_profile_initiator::Table,
        address: DeviceId,
        profile: ProfileId,
        channels: ci_profile::Channels,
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
            .any(|o| o.held.manager() == manager || o.added.manager() == manager)
    }
}

#[cfg(test)]
mod tests;
