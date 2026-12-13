//! The MPE Profile zones of one Group, sharing no channel (M2-120 §3.4).

use super::ZoneSpan;
use crate::mpe::Zone;
use tutti_midi1::MidiChannel;

/// Two zones of a [`ZoneSet`] that share a channel (M2-120 §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the MPE zones of channels {} and {} overlap", .held.manager().get(), .added.manager().get())]
pub struct OverlapError {
    /// The zone already in the set.
    pub held: ZoneSpan,
    /// The zone that was added.
    pub added: ZoneSpan,
}

/// A zone of the MPE Profile: it occupies [`span`](Self::span)'s channels.
pub trait Zoned: Copy {
    /// The channels the zone occupies.
    fn span(&self) -> ZoneSpan;
}

impl Zoned for ZoneSpan {
    fn span(&self) -> ZoneSpan {
        *self
    }
}

impl Zoned for Zone {
    fn span(&self) -> ZoneSpan {
        Zone::span(self)
    }
}

/// A list of zones that is not a [`ZoneSet`].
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
/// One set over every zone type: `ZoneSet<ZoneSpan>` is the channels a Group's enabled zones
/// occupy, and `ZoneSet<Zone>` is the same zones with the range, response and features a
/// MIDI-CI peer set. Both hold the one fact of section 3.4, so one type keeps its order and
/// overlap rule.
///
/// [`with`](Self::with) refuses a zone that shares a channel with one held. The zones are kept in
/// order of their Manager, so equal sets compare equal whatever order their zones were added in.
/// There is no empty set: [`single`](Self::single) and [`with`](Self::with) build every set.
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
    /// The most zones: eight, each with two channels at least.
    pub const MAX: usize = ZONES;

    /// The set of `zone` alone.
    #[must_use]
    pub const fn single(zone: Z) -> Self {
        let mut zones = [None; ZONES];
        zones[0] = Some(zone);
        Self { zones }
    }

    /// The set with `zone` added.
    ///
    /// # Errors
    ///
    /// [`OverlapError`] when `zone` shares a channel with a zone held, which
    /// every ninth zone does.
    pub fn with(self, zone: Z) -> Result<Self, OverlapError> {
        if let Some(held) = self.zones().find(|held| held.span().overlaps(zone.span())) {
            return Err(OverlapError {
                held: held.span(),
                added: zone.span(),
            });
        }
        // The zones share no channel and each has two, so one of the eight places is free: the
        // zone takes the place of the first that is free or has a higher Manager, and the zones
        // from there move up, the last (free) one wrapping to the front of them.
        let mut zones = self.zones;
        let at = zones
            .iter()
            .position(|held| held.is_none_or(|held| held.span().manager() > zone.span().manager()))
            .unwrap_or(ZONES - 1);
        zones[at..].rotate_right(1);
        zones[at] = Some(zone);
        Ok(Self { zones })
    }

    /// The zones, lowest Manager Channel first.
    pub fn zones(&self) -> impl Iterator<Item = Z> + Clone + '_ {
        self.zones.iter().copied().flatten()
    }

    /// The zone that has `channel`, as its Manager or as a Member.
    #[must_use]
    pub fn zone_of(&self, channel: MidiChannel) -> Option<Z> {
        self.zones().find(|z| z.span().contains(channel))
    }
}

#[cfg(test)]
mod tests;
