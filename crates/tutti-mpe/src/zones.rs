//! The Zones of an MPE 1.1 instrument (M1-100 sections 1.5.1, 2.2.1 and 2.2.5): a zone with its
//! Pitch Bend Sensitivities, and the one or two zones of an instrument.

use alloc::vec::Vec;
use tutti_midi1::parameter_number::PitchBendSensitivity;
use tutti_midi1::{MidiChannel, U7};

use crate::mcm;
use crate::zone::{self, Configuration, Kind, MemberCount};

/// An MPE zone: its [`Configuration`] (which channels it uses) and the pitch bend range of its Manager
/// Channel and of its Member Channels (M1-100 section 2.2.5). An MPE Configuration Message
/// ([`mcm::Message`]) declares one; `From<Configuration>` gives the zone with the default ranges, 2 semitones on
/// the Manager Channel and 48 on the Member Channels.
///
/// # Examples
///
/// ```
/// use tutti_midi1::MidiChannel;
/// use tutti_mpe::Zone;
/// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
///
/// let zone = Zone::from(Configuration::new(Kind::Lower, MemberCount::new(7).unwrap()));
/// let member = MidiChannel::new(3).unwrap();
/// assert_eq!(zone.pitch_bend_sensitivity(member), Zone::MEMBER_CHANNEL_DEFAULT);
/// ```
///
/// There is no zone for a deactivated one ([`mcm::Message::Deactivate`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Zone {
    configuration: Configuration,
    manager: PitchBendSensitivity,
    member: PitchBendSensitivity,
}

impl From<Configuration> for Zone {
    /// The zone of `configuration` at the default Pitch Bend Sensitivities
    /// ([`MANAGER_CHANNEL_DEFAULT`](Self::MANAGER_CHANNEL_DEFAULT) and [`MEMBER_CHANNEL_DEFAULT`](Self::MEMBER_CHANNEL_DEFAULT)),
    /// which a receiver of an MPE Configuration Message resets them to (M1-100 section 2.2.5).
    /// [`with_manager_channel_pitch_bend_sensitivity`](Self::with_manager_channel_pitch_bend_sensitivity) and
    /// [`with_member_channel_pitch_bend_sensitivity`](Self::with_member_channel_pitch_bend_sensitivity) set them by name, so the two cannot be
    /// swapped.
    fn from(configuration: Configuration) -> Self {
        Self {
            configuration,
            manager: Self::MANAGER_CHANNEL_DEFAULT,
            member: Self::MEMBER_CHANNEL_DEFAULT,
        }
    }
}

impl Zone {
    /// The Pitch Bend Sensitivity an MPE 1.1 Manager Channel starts at, and an MPE Configuration
    /// Message resets it to: 2 semitones (M1-100 section 2.2.5).
    pub const MANAGER_CHANNEL_DEFAULT: PitchBendSensitivity =
        PitchBendSensitivity::from_semitones(U7::new(2).unwrap());

    /// The Pitch Bend Sensitivity an MPE 1.1 Member Channel starts at, and an MPE Configuration
    /// Message resets it to: the per-note default of 48 semitones (M1-100 section 2.2.5).
    pub const MEMBER_CHANNEL_DEFAULT: PitchBendSensitivity =
        PitchBendSensitivity::from_semitones(U7::new(48).unwrap());

    /// The zone with its Manager Channel's Pitch Bend Sensitivity `sensitivity`, which applies to
    /// every note in the zone at once.
    #[must_use]
    pub const fn with_manager_channel_pitch_bend_sensitivity(
        self,
        sensitivity: PitchBendSensitivity,
    ) -> Self {
        Self {
            manager: sensitivity,
            ..self
        }
    }

    /// The zone with its Member Channels' Pitch Bend Sensitivity `sensitivity`, which applies to a
    /// channel's single note.
    #[must_use]
    pub const fn with_member_channel_pitch_bend_sensitivity(
        self,
        sensitivity: PitchBendSensitivity,
    ) -> Self {
        Self {
            member: sensitivity,
            ..self
        }
    }

    /// Returns the pitch bend range that applies to notes on `channel`: the Manager Channel's
    /// on the Manager Channel, the Member Channels' anywhere else.
    #[must_use]
    pub fn pitch_bend_sensitivity(self, channel: MidiChannel) -> PitchBendSensitivity {
        if self.configuration.is_manager_channel(channel) {
            self.manager
        } else {
            self.member
        }
    }

    /// The zone's kind, member count and where its channels sit.
    #[must_use]
    pub const fn configuration(self) -> Configuration {
        self.configuration
    }

    /// The zone without the Member Channels `claimed` takes, or `None` when it keeps none or loses
    /// its Manager Channel: the members it keeps stay next to its Manager Channel (M1-100 section
    /// 2.2.1).
    fn without_channels_of(self, claimed: Configuration) -> Option<Self> {
        if claimed.contains(self.configuration.manager_channel()) {
            return None;
        }
        let kept = self
            .configuration
            .member_channels()
            .filter(|&channel| !claimed.contains(channel))
            .count();
        let member_count = u8::try_from(kept).ok().and_then(MemberCount::new)?;
        Some(Self {
            configuration: Configuration::new(self.configuration.kind(), member_count),
            ..self
        })
    }
}

/// The Zones of one instrument (M1-100 section 2.2.1: "either one Zone or two Zones"): a Lower
/// Zone, an Upper Zone, or both. The two zones never share a
/// channel. There is no empty `Zones`; use `Option<Zones>`, where `None` means MPE is
/// off (M1-100's MPE Mode is "enabled in a controller or a synthesizer when at least one MPE Zone
/// is configured").
///
/// Sixteen channels less two Manager Channels leave 14 members to share between the Lower Zone's
/// `1..=l` and the Upper Zone's `15-u..=14`. The zones are kept by kind, so equal sets compare
/// equal whatever order their zones were added in. Removing the last zone leaves `None`
/// ([`without`](Self::without)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "Vec<Zone>", into = "Vec<Zone>"))]
pub struct Zones {
    lower: Option<Zone>,
    upper: Option<Zone>,
}

impl From<Zones> for Vec<Zone> {
    fn from(zones: Zones) -> Self {
        zones.zones().copied().collect()
    }
}

impl TryFrom<Vec<Zone>> for Zones {
    type Error = zone::Error;

    fn try_from(zones: Vec<Zone>) -> Result<Self, Self::Error> {
        let mut zones = zones.into_iter();
        let first = zones.next().ok_or(zone::Error::Empty)?;
        zones.try_fold(Self::from_zone(first), |set, zone| {
            if set.zone(zone.configuration().kind()).is_some() {
                return Err(zone::Error::Overlap);
            }
            set.with(zone)
        })
    }
}

impl Zones {
    /// The set of `zone` alone.
    #[must_use]
    pub const fn from_zone(zone: Zone) -> Self {
        match zone.configuration().kind() {
            Kind::Lower => Self {
                lower: Some(zone),
                upper: None,
            },
            Kind::Upper => Self {
                lower: None,
                upper: Some(zone),
            },
        }
    }

    /// The set with `zone` of its kind, in place of the zone of that kind.
    ///
    /// # Errors
    ///
    /// [`zone::Error::Overlap`] when it shares a channel with the zone of the other kind.
    pub fn with(self, zone: Zone) -> Result<Self, zone::Error> {
        let other = match zone.configuration().kind() {
            Kind::Lower => self.upper,
            Kind::Upper => self.lower,
        };
        if other.is_some_and(|kept| kept.configuration().overlaps(zone.configuration())) {
            return Err(zone::Error::Overlap);
        }
        Ok(match zone.configuration().kind() {
            Kind::Lower => Self {
                lower: Some(zone),
                ..self
            },
            Kind::Upper => Self {
                upper: Some(zone),
                ..self
            },
        })
    }

    /// The zones a receiver holds after the MPE Configuration Message `message`, from the zones `zones`
    /// it kept (M1-100 section 2.2.1): the newer message takes precedence.
    ///
    /// [`mcm::Message::Configure`] sets the zone of its kind to that many Member Channels, with the default
    /// Pitch Bend Sensitivities ([`Zone::MANAGER_CHANNEL_DEFAULT`],
    /// [`Zone::MEMBER_CHANNEL_DEFAULT`], section 2.2.5), and the channels it claims come
    /// off the other zone, from the end that meets it ("the most recent message shall take
    /// precedence (those MIDI Channels are reassigned to the newer Zone)"). A zone left with no
    /// Member Channels is deactivated ("If this results in a Zone having no Member Channels, that
    /// Zone shall be deactivated"), and one that keeps some keeps its sensitivities. [`mcm::Message::Deactivate`]
    /// takes its zone out. `None` when no zone is left, which deactivates MPE Mode.
    ///
    /// [`with`](Self::with) and the `TryFrom<Vec<Zone>>` conversion refuse overlapping zones
    /// instead: a caller that builds zones directly states channels no message took.
    #[must_use]
    pub fn apply(zones: Option<Self>, message: mcm::Message) -> Option<Self> {
        match message {
            mcm::Message::Deactivate(kind) => zones?.without(kind),
            mcm::Message::Configure(configuration) => {
                let kind = configuration.kind();
                let newer = Zone::from(configuration);
                let older = zones
                    .and_then(|zones| zones.zone(kind.other()).copied())
                    .and_then(|other| other.without_channels_of(newer.configuration()));
                Some(match kind {
                    Kind::Lower => Self {
                        lower: Some(newer),
                        upper: older,
                    },
                    Kind::Upper => Self {
                        lower: older,
                        upper: Some(newer),
                    },
                })
            }
        }
    }

    /// The set without its zone of `kind`, or `None` when that was the only one. A kind with no
    /// zone leaves the set as it is.
    #[must_use]
    pub const fn without(self, kind: Kind) -> Option<Self> {
        let rest = match kind {
            Kind::Lower => Self {
                lower: None,
                ..self
            },
            Kind::Upper => Self {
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

    /// The zone of `kind`, if the set has one.
    #[must_use]
    pub const fn zone(&self, kind: Kind) -> Option<&Zone> {
        match kind {
            Kind::Lower => self.lower.as_ref(),
            Kind::Upper => self.upper.as_ref(),
        }
    }

    /// The zones, the lower one first.
    pub fn zones(&self) -> impl Iterator<Item = &Zone> + Clone {
        self.lower.iter().chain(self.upper.iter())
    }

    /// The zone that owns `channel` (as its Manager Channel or one of its Member Channels), if
    /// any. The zones share no channel, so there is at most one.
    #[must_use]
    pub fn zone_of(&self, channel: MidiChannel) -> Option<&Zone> {
        self.zones()
            .find(|zone| zone.configuration().contains(channel))
    }
}

impl<'a> IntoIterator for &'a Zones {
    type Item = &'a Zone;
    type IntoIter = core::iter::Flatten<core::array::IntoIter<Option<&'a Zone>, 2>>;

    /// The zones there are, the lower first, as [`zones`](Zones::zones).
    fn into_iter(self) -> Self::IntoIter {
        [self.zone(Kind::Lower), self.zone(Kind::Upper)]
            .into_iter()
            .flatten()
    }
}

#[cfg(test)]
mod tests;
