//! The MPE 1.1 zones of an instrument (M1-100): a zone with its bend ranges, and the zones of one
//! Group.

use alloc::vec::Vec;
use tutti_ump::{MidiChannel, MidiGroup, Ump};

use crate::mcm::Known;
use crate::{Mcm, MemberCount, MpeLayout, MpeZone, PitchBendSensitivity};

/// One MPE 1.1 zone (M1-100): a side, which fixes the Manager Channel at Channel 1 or 16 and the
/// way the Member Channels count, a member count, and a bend range for the Manager Channel and one
/// for the Member Channels (section 2.2.5). It is what an MPE Configuration Message declares
/// ([`Mpe11Zones::configuration`], [`Mcm`]); the channels it occupies are its
/// [`layout`](Self::layout).
///
/// There is no zone for a disabled one ([`Mcm::Disable`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Mpe11Zone {
    side: MpeZone,
    member_count: MemberCount,
    manager: PitchBendSensitivity,
    member: PitchBendSensitivity,
}

impl Mpe11Zone {
    /// A zone on `side` of `member_count` members, its Manager Channel's bend range `manager` and
    /// its Member Channels' `member`. A receiver of an MPE Configuration Message resets the ranges
    /// to [`PitchBendSensitivity::MPE_MANAGER_DEFAULT`] and
    /// [`PitchBendSensitivity::MPE_MEMBER_DEFAULT`].
    #[must_use]
    pub const fn new(
        side: MpeZone,
        member_count: MemberCount,
        manager: PitchBendSensitivity,
        member: PitchBendSensitivity,
    ) -> Self {
        Self {
            side,
            member_count,
            manager,
            member,
        }
    }

    /// Which of the two zones this is.
    #[inline]
    #[must_use]
    pub const fn side(&self) -> MpeZone {
        self.side
    }

    /// How many Member Channels the zone claims.
    #[inline]
    #[must_use]
    pub const fn member_count(&self) -> MemberCount {
        self.member_count
    }

    /// The Manager Channel's bend range, which applies to every note in the zone at once (default
    /// 2 semitones).
    #[inline]
    #[must_use]
    pub const fn manager_range(&self) -> PitchBendSensitivity {
        self.manager
    }

    /// The Member Channels' bend range, which applies to a channel's single note (default 48; the
    /// Manager's 2 would bend a per-note gesture a 24th as far).
    #[inline]
    #[must_use]
    pub const fn member_range(&self) -> PitchBendSensitivity {
        self.member
    }

    /// The bend range that applies to `channel`: the Manager Channel's on the Manager Channel, the
    /// Member Channels' anywhere else.
    ///
    /// Use this rather than assuming a role's range: picking the wrong one is a silent 24x pitch
    /// error.
    #[inline]
    #[must_use]
    pub fn pitch_bend_range_for(&self, channel: MidiChannel) -> PitchBendSensitivity {
        if self.layout().is_manager_channel(channel) {
            self.manager
        } else {
            self.member
        }
    }

    /// Where the zone's channels sit.
    #[inline]
    #[must_use]
    pub const fn layout(&self) -> MpeLayout {
        MpeLayout::new(self.side, self.member_count)
    }

    /// The zone without the Member Channels `claimed` takes, or `None` when it keeps none or loses
    /// its Manager Channel: the members it keeps stay next to its Manager Channel (M1-100 section
    /// 2.2.1).
    fn without_channels_of(self, claimed: MpeLayout) -> Option<Self> {
        if claimed.contains(self.layout().manager_channel()) {
            return None;
        }
        let kept = self
            .layout()
            .member_channels()
            .filter(|&channel| !claimed.contains(channel))
            .count();
        let member_count = u8::try_from(kept).ok().and_then(MemberCount::new)?;
        Some(Self {
            member_count,
            ..self
        })
    }
}

/// A list of zones that is not a set of MPE 1.1 zones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum MpeZonesError {
    /// The list holds no zone.
    #[error("no MPE zone")]
    Empty,
    /// The list holds two zones of one side.
    #[error("two MPE zones on the {0:?} side")]
    SameSide(MpeZone),
    /// Two zones share a channel.
    #[error("MPE zones share a channel")]
    Overlap,
}

/// The MPE 1.1 zones of an instrument or of one Group: a Lower Zone, an Upper Zone or both,
/// sharing no channel. `Option<Mpe11Zones>` is the state of M1-100's MPE Mode ("enabled in a
/// controller or a synthesizer when at least one MPE Zone is configured"): `None` is no zone.
///
/// Sixteen channels less two Manager Channels leave 14 members to share between the Lower Zone's
/// `1..=l` and the Upper Zone's `15-u..=14`. The zones are kept by side, so equal sets compare
/// equal whatever order their zones were added in. There is no empty set: no zones is no
/// `Mpe11Zones` ([`without`](Self::without)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "Vec<Mpe11Zone>", into = "Vec<Mpe11Zone>")
)]
pub struct Mpe11Zones {
    lower: Option<Mpe11Zone>,
    upper: Option<Mpe11Zone>,
}

impl From<Mpe11Zones> for Vec<Mpe11Zone> {
    fn from(zones: Mpe11Zones) -> Self {
        zones.zones().copied().collect()
    }
}

impl TryFrom<Vec<Mpe11Zone>> for Mpe11Zones {
    type Error = MpeZonesError;

    fn try_from(zones: Vec<Mpe11Zone>) -> Result<Self, Self::Error> {
        let mut zones = zones.into_iter();
        let first = zones.next().ok_or(MpeZonesError::Empty)?;
        zones.try_fold(Self::single(first), |set, zone| {
            if set.on(zone.side()).is_some() {
                return Err(MpeZonesError::SameSide(zone.side()));
            }
            set.with(zone)
        })
    }
}

impl Mpe11Zones {
    /// The set of `zone` alone.
    #[must_use]
    pub const fn single(zone: Mpe11Zone) -> Self {
        match zone.side() {
            MpeZone::Lower => Self {
                lower: Some(zone),
                upper: None,
            },
            MpeZone::Upper => Self {
                lower: None,
                upper: Some(zone),
            },
        }
    }

    /// The set with `zone` on its side, in place of the zone that was there.
    ///
    /// # Errors
    ///
    /// [`MpeZonesError::Overlap`] when it shares a channel with the zone on the other side.
    pub fn with(self, zone: Mpe11Zone) -> Result<Self, MpeZonesError> {
        let other = match zone.side() {
            MpeZone::Lower => self.upper,
            MpeZone::Upper => self.lower,
        };
        if other.is_some_and(|held| held.layout().overlaps(zone.layout())) {
            return Err(MpeZonesError::Overlap);
        }
        Ok(match zone.side() {
            MpeZone::Lower => Self {
                lower: Some(zone),
                ..self
            },
            MpeZone::Upper => Self {
                upper: Some(zone),
                ..self
            },
        })
    }

    /// The zones a receiver holds after the MPE Configuration Message `mcm`, from the zones `zones`
    /// it held (M1-100 section 2.2.1): the newer message takes precedence.
    ///
    /// [`Mcm::Configure`] sets the zone of its side to that many Member Channels, with the default
    /// bend ranges ([`PitchBendSensitivity::MPE_MANAGER_DEFAULT`],
    /// [`PitchBendSensitivity::MPE_MEMBER_DEFAULT`], section 2.2.5), and the channels it claims come
    /// off the other zone, from the end that meets it ("the most recent message shall take
    /// precedence (those MIDI Channels are reassigned to the newer Zone)"). A zone left with no
    /// Member Channels is deactivated ("If this results in a Zone having no Member Channels, that
    /// Zone shall be deactivated"), and one that keeps some keeps its ranges. [`Mcm::Disable`]
    /// takes its zone out. `None` when no zone is left, which deactivates MPE Mode.
    ///
    /// [`with`](Self::with) and the `TryFrom<Vec<Mpe11Zone>>` conversion refuse overlapping zones
    /// instead: a caller that builds zones directly states channels no message took.
    #[must_use]
    pub fn apply(zones: Option<Self>, mcm: Mcm) -> Option<Self> {
        match mcm {
            Mcm::Disable { zone } => zones?.without(zone),
            Mcm::Configure { zone, members } => {
                let newer = Mpe11Zone::new(
                    zone,
                    members,
                    PitchBendSensitivity::MPE_MANAGER_DEFAULT,
                    PitchBendSensitivity::MPE_MEMBER_DEFAULT,
                );
                let older = zones
                    .and_then(|zones| zones.on(zone.other()).copied())
                    .and_then(|other| other.without_channels_of(newer.layout()));
                Some(match zone {
                    MpeZone::Lower => Self {
                        lower: Some(newer),
                        upper: older,
                    },
                    MpeZone::Upper => Self {
                        lower: older,
                        upper: Some(newer),
                    },
                })
            }
        }
    }

    /// The MPE Configuration Messages (M1-100 section 2.2.1) in `group` that take a receiver
    /// configured with the zones `had` to `want`: one with no Member Channels for each zone `had`
    /// has and `want` has not, then one for each zone `want` has with Member Channels `had` has
    /// not, the Lower Zone's first. A zone that goes is turned off before another one is
    /// configured, so a zone that takes its channels never overlaps it. A zone that stays as it is,
    /// whatever its ranges, is no message, since the message has neither. Each message is
    /// [`Mcm::to_ump`].
    pub fn configuration(
        had: Option<Self>,
        want: Option<Self>,
        group: MidiGroup,
    ) -> impl Iterator<Item = Ump> {
        let known = |side| match had.and_then(|zones| zones.on(side).copied()) {
            Some(zone) => Known::Members(zone.member_count()),
            None => Known::Off,
        };
        Self::messages(
            group,
            [
                (
                    known(MpeZone::Lower),
                    Self::members_on(want, MpeZone::Lower),
                ),
                (
                    known(MpeZone::Upper),
                    Self::members_on(want, MpeZone::Upper),
                ),
            ],
        )
    }

    /// The MPE Configuration Messages in `group` that take a receiver whose configuration is not
    /// known to `want`: as [`configuration`](Self::configuration), with a message for each zone,
    /// one with no Member Channels for a zone `want` has not.
    pub fn full_configuration(want: Option<Self>, group: MidiGroup) -> impl Iterator<Item = Ump> {
        Self::messages(
            group,
            [
                (Known::Unknown, Self::members_on(want, MpeZone::Lower)),
                (Known::Unknown, Self::members_on(want, MpeZone::Upper)),
            ],
        )
    }

    /// The messages that take each side, Lower then Upper, from what the sender knows of it to
    /// what it wants, the ones that turn a zone off first.
    fn messages(
        group: MidiGroup,
        [lower, upper]: [(Known, Option<MemberCount>); 2],
    ) -> impl Iterator<Item = Ump> {
        let mut mcms = [(MpeZone::Lower, lower), (MpeZone::Upper, upper)]
            .map(|(side, (known, want))| Mcm::between(side, known, want));
        mcms.sort_unstable_by_key(|mcm| mcm.map(|mcm| (mcm.is_configure(), mcm.zone())));
        mcms.into_iter().flatten().map(move |mcm| mcm.to_ump(group))
    }

    /// How many Member Channels the zone of `zones` on `side` has, if it has one.
    fn members_on(zones: Option<Self>, side: MpeZone) -> Option<MemberCount> {
        zones?.on(side).map(Mpe11Zone::member_count)
    }

    /// The set without its zone on `side`, or `None` when that was the only one. A side with no
    /// zone leaves the set as it is.
    #[must_use]
    pub const fn without(self, side: MpeZone) -> Option<Self> {
        let rest = match side {
            MpeZone::Lower => Self {
                lower: None,
                ..self
            },
            MpeZone::Upper => Self {
                upper: None,
                ..self
            },
        };
        if rest.lower.is_none() && rest.upper.is_none() {
            None
        } else {
            Some(rest)
        }
    }

    /// The zone on `side`, if the set has one.
    #[must_use]
    pub const fn on(&self, side: MpeZone) -> Option<&Mpe11Zone> {
        match side {
            MpeZone::Lower => self.lower.as_ref(),
            MpeZone::Upper => self.upper.as_ref(),
        }
    }

    /// The zones, the lower one first.
    pub fn zones(&self) -> impl Iterator<Item = &Mpe11Zone> + Clone {
        self.lower.iter().chain(self.upper.iter())
    }

    /// The zone that owns `channel` (as its Manager Channel or one of its Member Channels), if
    /// any. The zones share no channel, so there is at most one.
    #[must_use]
    pub fn zone_of(&self, channel: MidiChannel) -> Option<&Mpe11Zone> {
        self.zones().find(|zone| zone.layout().contains(channel))
    }
}

#[cfg(test)]
mod tests;
