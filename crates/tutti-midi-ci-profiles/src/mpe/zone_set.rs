//! The MPE Profile zones of one Group, sharing no channel (M2-120 §3.4).

use crate::mpe::Zone;
use alloc::vec::Vec;
use tutti_midi1::MidiChannel;
use tutti_mpe::profile;

/// Two zones of a [`ZoneSet`] that share a channel (M2-120 §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the MPE zones of channels {} and {} overlap", .existing.manager_channel().get(), .added.manager_channel().get())]
pub struct OverlapError {
    /// The zone already in the set.
    pub existing: profile::Zone,
    /// The zone that was added.
    pub added: profile::Zone,
}

/// Something that covers a zone's Channels (M2-120 section 3.4).
pub trait Zoned: Copy {
    /// The channels the zone occupies.
    fn span(&self) -> profile::Zone;
}

impl Zoned for profile::Zone {
    fn span(&self) -> profile::Zone {
        *self
    }
}

impl Zoned for Zone {
    fn span(&self) -> profile::Zone {
        Zone::span(self)
    }
}

/// A list of zones that is not a [`ZoneSet`]: it is empty or two zones share a Channel (M2-120
/// §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ZoneSetError {
    /// The list holds no zone.
    #[error("no MPE Profile zone")]
    Empty,
    /// Two zones share a channel.
    #[error(transparent)]
    Overlap(#[from] OverlapError),
}

/// The MPE Profile zones of one Group: at least one, in order of Manager
/// Channel, no two sharing a channel (M2-120 §3.4). Sixteen channels hold at
/// most [`MAX`](Self::MAX) zones of two.
///
/// No two zones may share a Channel: [`with`](Self::with) refuses one that does.
/// `ZoneSet<profile::Zone>` is the Channels a Group's enabled zones occupy, and `ZoneSet<Zone>` is
/// the same zones with the range, response and features a MIDI-CI peer set.
///
/// The zones are kept in order of their Manager, so equal sets compare equal whatever order
/// their zones were added in. There is no empty set: [`single`](Self::single) and
/// [`with`](Self::with) build every set.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::mpe::ZoneSet;
/// use tutti_midi1::MidiChannel;
/// use tutti_mpe::zone::MemberCount;
/// use tutti_mpe::profile;
///
/// let span = |manager: u8, members: u8| {
///     profile::Zone::new(MidiChannel::new(manager).unwrap(), MemberCount::new(members).unwrap()).unwrap()
/// };
/// let set = ZoneSet::single(span(8, 3)).with(span(0, 3)).unwrap();
/// // The zones are in order of Manager Channel.
/// assert_eq!(set.zones().next(), Some(span(0, 3)));
/// // A zone that shares a Channel is refused.
/// assert!(set.with(span(2, 3)).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(
        try_from = "Vec<Z>",
        into = "Vec<Z>",
        bound(
            serialize = "Z: Zoned + serde::Serialize",
            deserialize = "Z: Zoned + serde::Deserialize<'de>"
        )
    )
)]
pub struct ZoneSet<Z> {
    zones: [Option<Z>; ZONES],
}

/// The most zones a set holds.
const ZONES: usize = 8;

impl<Z: Zoned> From<ZoneSet<Z>> for Vec<Z> {
    fn from(set: ZoneSet<Z>) -> Self {
        set.zones().collect()
    }
}

impl<Z: Zoned> TryFrom<Vec<Z>> for ZoneSet<Z> {
    type Error = ZoneSetError;

    fn try_from(zones: Vec<Z>) -> Result<Self, Self::Error> {
        let mut zones = zones.into_iter();
        let first = zones.next().ok_or(ZoneSetError::Empty)?;
        Ok(zones.try_fold(Self::single(first), Self::with)?)
    }
}

impl<Z: Zoned> ZoneSet<Z> {
    /// The most zones a set holds: eight, each with at least two Channels.
    pub const MAX: usize = ZONES;

    /// Creates the set that holds `zone` alone.
    ///
    /// # Examples
    ///
    /// See the example on [`ZoneSet`].
    #[must_use]
    pub const fn single(zone: Z) -> Self {
        let mut zones = [None; ZONES];
        zones[0] = Some(zone);
        Self { zones }
    }

    /// Returns the set with `zone` added.
    ///
    /// # Errors
    ///
    /// [`OverlapError`] if `zone` shares a Channel with a zone already kept. A set holds at most
    /// [`MAX`](Self::MAX) zones, so a ninth zone always shares one.
    ///
    /// # Examples
    ///
    /// See the example on [`ZoneSet`].
    pub fn with(self, zone: Z) -> Result<Self, OverlapError> {
        if let Some(kept) = self.zones().find(|kept| kept.span().overlaps(zone.span())) {
            return Err(OverlapError {
                existing: kept.span(),
                added: zone.span(),
            });
        }
        // The zones share no channel and each has two, so one of the eight places is free: the
        // zone takes the place of the first that is free or has a higher Manager, and the zones
        // from there move up, the last (free) one wrapping to the front of them.
        let mut zones = self.zones;
        let at = zones
            .iter()
            .position(|kept| {
                kept.is_none_or(|kept| {
                    kept.span().manager_channel() > zone.span().manager_channel()
                })
            })
            .unwrap_or(ZONES - 1);
        zones[at..].rotate_right(1);
        zones[at] = Some(zone);
        Ok(Self { zones })
    }

    /// Returns the zones, lowest Manager Channel first.
    pub fn zones(&self) -> impl Iterator<Item = Z> + Clone + '_ {
        self.zones.iter().copied().flatten()
    }

    /// Returns the zone that has `channel` as its Manager or as a Member.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_mpe::profile;
    /// # use tutti_mpe::zone::MemberCount;
    /// # let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
    /// use tutti_midi_ci_profiles::mpe::ZoneSet;
    ///
    /// let set = ZoneSet::single(span);
    /// assert_eq!(set.zone_of(MidiChannel::new(3).unwrap()), Some(span));
    /// assert_eq!(set.zone_of(MidiChannel::new(12).unwrap()), None);
    /// ```
    #[must_use]
    pub fn zone_of(&self, channel: MidiChannel) -> Option<Z> {
        self.zones().find(|z| z.span().contains(channel))
    }
}

#[cfg(test)]
mod tests;
