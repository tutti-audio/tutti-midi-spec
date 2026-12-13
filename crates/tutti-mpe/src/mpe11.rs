//! The MPE 1.1 zones of an instrument (M1-100): a zone with its Pitch Bend Sensitivities, and the zones of one
//! Group.

use alloc::vec::Vec;
use tutti_midi1::parameter_number::PitchBendSensitivity;
use tutti_midi1::{MidiChannel, U7};

use crate::zone::{self, Layout, Side};
use crate::{Mcm, MemberCount};

/// An MPE zone: its [`Layout`] (which channels it uses) and the pitch bend range of its Manager
/// Channel and of its Member Channels (M1-100 section 2.2.5). An MPE Configuration Message
/// ([`Mcm`]) declares one; `From<Layout>` gives the zone with the default ranges, 2 semitones on
/// the Manager Channel and 48 on the Member Channels.
///
/// # Examples
///
/// ```
/// use tutti_midi1::MidiChannel;
/// use tutti_mpe::{Mpe11Zone, MemberCount};
/// use tutti_mpe::zone::{Layout, Side};
///
/// let zone = Mpe11Zone::from(Layout::new(Side::Lower, MemberCount::new(7).unwrap()));
/// let member = MidiChannel::new(3).unwrap();
/// assert_eq!(zone.bend_sensitivity(member), Mpe11Zone::MEMBER_DEFAULT);
/// ```
///
/// There is no zone for a deactivated one ([`Mcm::Deactivate`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Mpe11Zone {
    layout: Layout,
    manager: PitchBendSensitivity,
    member: PitchBendSensitivity,
}

impl From<Layout> for Mpe11Zone {
    /// The zone of `layout` at the default Pitch Bend Sensitivities
    /// ([`MANAGER_DEFAULT`](Self::MANAGER_DEFAULT) and [`MEMBER_DEFAULT`](Self::MEMBER_DEFAULT)),
    /// which a receiver of an MPE Configuration Message resets them to (M1-100 section 2.2.5).
    /// [`manager_sensitivity`](Self::manager_sensitivity) and
    /// [`member_sensitivity`](Self::member_sensitivity) set them by name, so the two cannot be
    /// swapped.
    fn from(layout: Layout) -> Self {
        Self {
            layout,
            manager: Self::MANAGER_DEFAULT,
            member: Self::MEMBER_DEFAULT,
        }
    }
}

impl Mpe11Zone {
    /// The Pitch Bend Sensitivity an MPE 1.1 Manager Channel starts at, and an MPE Configuration
    /// Message resets it to: 2 semitones (M1-100 section 2.2.5).
    pub const MANAGER_DEFAULT: PitchBendSensitivity =
        PitchBendSensitivity::from_semitones(U7::new(2).unwrap());

    /// The Pitch Bend Sensitivity an MPE 1.1 Member Channel starts at, and an MPE Configuration
    /// Message resets it to: the per-note default of 48 semitones (M1-100 section 2.2.5).
    pub const MEMBER_DEFAULT: PitchBendSensitivity =
        PitchBendSensitivity::from_semitones(U7::new(48).unwrap());

    /// The zone with its Manager Channel's Pitch Bend Sensitivity `sensitivity`, which applies to
    /// every note in the zone at once.
    #[must_use]
    pub const fn manager_sensitivity(self, sensitivity: PitchBendSensitivity) -> Self {
        Self {
            manager: sensitivity,
            ..self
        }
    }

    /// The zone with its Member Channels' Pitch Bend Sensitivity `sensitivity`, which applies to a
    /// channel's single note.
    #[must_use]
    pub const fn member_sensitivity(self, sensitivity: PitchBendSensitivity) -> Self {
        Self {
            member: sensitivity,
            ..self
        }
    }

    /// Returns the pitch bend range that applies to notes on `channel`: the Manager Channel's
    /// on the Manager Channel, the Member Channels' anywhere else.
    #[must_use]
    pub fn bend_sensitivity(self, channel: MidiChannel) -> PitchBendSensitivity {
        if self.layout.is_manager_channel(channel) {
            self.manager
        } else {
            self.member
        }
    }

    /// The zone's side, member count and where its channels sit.
    #[must_use]
    pub const fn layout(self) -> Layout {
        self.layout
    }

    /// The zone without the Member Channels `claimed` takes, or `None` when it keeps none or loses
    /// its Manager Channel: the members it keeps stay next to its Manager Channel (M1-100 section
    /// 2.2.1).
    fn without_channels_of(self, claimed: Layout) -> Option<Self> {
        if claimed.contains(self.layout.manager_channel()) {
            return None;
        }
        let kept = self
            .layout
            .member_channels()
            .filter(|&channel| !claimed.contains(channel))
            .count();
        let member_count = u8::try_from(kept).ok().and_then(MemberCount::new)?;
        Some(Self {
            layout: Layout::new(self.layout.side(), member_count),
            ..self
        })
    }
}

/// The zones of one instrument: a Lower Zone, an Upper Zone, or both. The two zones never share a
/// channel. There is no empty `Mpe11Zones`; use `Option<Mpe11Zones>`, where `None` means MPE is
/// off (M1-100's MPE Mode is "enabled in a controller or a synthesizer when at least one MPE Zone
/// is configured").
///
/// Sixteen channels less two Manager Channels leave 14 members to share between the Lower Zone's
/// `1..=l` and the Upper Zone's `15-u..=14`. The zones are kept by side, so equal sets compare
/// equal whatever order their zones were added in. Removing the last zone leaves `None`
/// ([`without`](Self::without)).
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
    type Error = zone::Error;

    fn try_from(zones: Vec<Mpe11Zone>) -> Result<Self, Self::Error> {
        let mut zones = zones.into_iter();
        let first = zones.next().ok_or(zone::Error::Empty)?;
        zones.try_fold(Self::from_zone(first), |set, zone| {
            if set.zone(zone.layout().side()).is_some() {
                return Err(zone::Error::Overlap);
            }
            set.with(zone)
        })
    }
}

impl Mpe11Zones {
    /// The set of `zone` alone.
    #[must_use]
    pub const fn from_zone(zone: Mpe11Zone) -> Self {
        match zone.layout().side() {
            Side::Lower => Self {
                lower: Some(zone),
                upper: None,
            },
            Side::Upper => Self {
                lower: None,
                upper: Some(zone),
            },
        }
    }

    /// The set with `zone` on its side, in place of the zone that was there.
    ///
    /// # Errors
    ///
    /// [`zone::Error::Overlap`] when it shares a channel with the zone on the other side.
    pub fn with(self, zone: Mpe11Zone) -> Result<Self, zone::Error> {
        let other = match zone.layout().side() {
            Side::Lower => self.upper,
            Side::Upper => self.lower,
        };
        if other.is_some_and(|held| held.layout().overlaps(zone.layout())) {
            return Err(zone::Error::Overlap);
        }
        Ok(match zone.layout().side() {
            Side::Lower => Self {
                lower: Some(zone),
                ..self
            },
            Side::Upper => Self {
                upper: Some(zone),
                ..self
            },
        })
    }

    /// The zones a receiver holds after the MPE Configuration Message `mcm`, from the zones `zones`
    /// it held (M1-100 section 2.2.1): the newer message takes precedence.
    ///
    /// [`Mcm::Configure`] sets the zone of its side to that many Member Channels, with the default
    /// Pitch Bend Sensitivities ([`Mpe11Zone::MANAGER_DEFAULT`],
    /// [`Mpe11Zone::MEMBER_DEFAULT`], section 2.2.5), and the channels it claims come
    /// off the other zone, from the end that meets it ("the most recent message shall take
    /// precedence (those MIDI Channels are reassigned to the newer Zone)"). A zone left with no
    /// Member Channels is deactivated ("If this results in a Zone having no Member Channels, that
    /// Zone shall be deactivated"), and one that keeps some keeps its sensitivities. [`Mcm::Deactivate`]
    /// takes its zone out. `None` when no zone is left, which deactivates MPE Mode.
    ///
    /// [`with`](Self::with) and the `TryFrom<Vec<Mpe11Zone>>` conversion refuse overlapping zones
    /// instead: a caller that builds zones directly states channels no message took.
    #[must_use]
    pub fn apply(zones: Option<Self>, mcm: Mcm) -> Option<Self> {
        match mcm {
            Mcm::Deactivate(side) => zones?.without(side),
            Mcm::Configure(layout) => {
                let side = layout.side();
                let newer = Mpe11Zone::from(layout);
                let older = zones
                    .and_then(|zones| zones.zone(side.other()).copied())
                    .and_then(|other| other.without_channels_of(newer.layout()));
                Some(match side {
                    Side::Lower => Self {
                        lower: Some(newer),
                        upper: older,
                    },
                    Side::Upper => Self {
                        lower: older,
                        upper: Some(newer),
                    },
                })
            }
        }
    }

    /// The set without its zone on `side`, or `None` when that was the only one. A side with no
    /// zone leaves the set as it is.
    #[must_use]
    pub const fn without(self, side: Side) -> Option<Self> {
        let rest = match side {
            Side::Lower => Self {
                lower: None,
                ..self
            },
            Side::Upper => Self {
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
    pub const fn zone(&self, side: Side) -> Option<&Mpe11Zone> {
        match side {
            Side::Lower => self.lower.as_ref(),
            Side::Upper => self.upper.as_ref(),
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
