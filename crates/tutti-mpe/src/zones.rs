//! The zones of an MPE instrument, with their pitch bend ranges (M1-100 sections 1.5.1, 2.2.1
//! and 2.2.5).

use alloc::vec::Vec;
use tutti_midi1::parameter_number::PitchBendSensitivity;
use tutti_midi1::{MidiChannel, U7};

use crate::mcm;
use crate::zone::{self, Configuration, Kind, MemberCount};

/// One MPE zone: the channels it uses and how far its pitch bend reaches.
///
/// The reach of a full bend is the *Pitch Bend Sensitivity*, in semitones. A zone has one for its
/// Manager Channel, which bends every note, and one for its Member Channels, which bend one note
/// each.
///
/// # Examples
///
/// A new zone has MPE's defaults, 2 semitones for the whole zone and 48 for a single note:
///
/// ```
/// use tutti_midi1::MidiChannel;
/// use tutti_mpe::Zone;
/// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
///
/// let zone = Zone::from(Configuration::new(Kind::Lower, MemberCount::new(7).unwrap()));
/// let manager = MidiChannel::new(0).unwrap();
/// let member = MidiChannel::new(3).unwrap();
/// assert_eq!(zone.pitch_bend_sensitivity(manager), Zone::MANAGER_CHANNEL_DEFAULT);
/// assert_eq!(zone.pitch_bend_sensitivity(member), Zone::MEMBER_CHANNEL_DEFAULT);
/// assert_eq!(zone.configuration().kind(), Kind::Lower);
/// ```
///
/// A `Zone` is always on. To turn one off, see [`Zones::without`].
///
/// Specification: M1-100 section 2.2.5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Zone {
    configuration: Configuration,
    manager: PitchBendSensitivity,
    member: PitchBendSensitivity,
}

impl From<Configuration> for Zone {
    /// The zone with the default pitch bend ranges, as after an MPE Configuration Message (M1-100
    /// section 2.2.5).
    ///
    /// Change them with
    /// [`with_manager_channel_pitch_bend_sensitivity`](Self::with_manager_channel_pitch_bend_sensitivity)
    /// and
    /// [`with_member_channel_pitch_bend_sensitivity`](Self::with_member_channel_pitch_bend_sensitivity).
    fn from(configuration: Configuration) -> Self {
        Self {
            configuration,
            manager: Self::MANAGER_CHANNEL_DEFAULT,
            member: Self::MEMBER_CHANNEL_DEFAULT,
        }
    }
}

impl Zone {
    /// The default bend range of a Manager Channel: 2 semitones.
    ///
    /// A zone starts with it, and an MPE Configuration Message resets to it (M1-100 section 2.2.5).
    pub const MANAGER_CHANNEL_DEFAULT: PitchBendSensitivity =
        PitchBendSensitivity::from_semitones(U7::new(2).unwrap());

    /// The default bend range of a Member Channel: 48 semitones, four octaves.
    ///
    /// A zone starts with it, and an MPE Configuration Message resets to it (M1-100 section 2.2.5).
    pub const MEMBER_CHANNEL_DEFAULT: PitchBendSensitivity =
        PitchBendSensitivity::from_semitones(U7::new(48).unwrap());

    /// Returns the zone with another bend range on its Manager Channel.
    ///
    /// A bend there moves every note in the zone at once. See
    /// [`with_member_channel_pitch_bend_sensitivity`](Self::with_member_channel_pitch_bend_sensitivity)
    /// for an example.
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

    /// Returns the zone with another bend range on its Member Channels.
    ///
    /// A bend there moves the one note on that channel.
    ///
    /// # Examples
    ///
    /// Narrowing the per-note bend to an octave leaves the whole-zone range alone:
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_midi1::parameter_number::PitchBendSensitivity;
    /// use tutti_mpe::Zone;
    /// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    ///
    /// let configuration = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// let octave = PitchBendSensitivity::from_semitones(U7::new(12).unwrap());
    /// let zone = Zone::from(configuration).with_member_channel_pitch_bend_sensitivity(octave);
    ///
    /// let member = configuration.lowest_member_channel();
    /// assert_eq!(zone.pitch_bend_sensitivity(member), octave);
    /// let manager = configuration.manager_channel();
    /// assert_eq!(zone.pitch_bend_sensitivity(manager), Zone::MANAGER_CHANNEL_DEFAULT);
    /// ```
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

    /// Returns the bend range that applies on `channel`.
    ///
    /// It is the Manager Channel's range on the Manager Channel, and the Member Channels' range for
    /// every other channel, inside the zone or not.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn pitch_bend_sensitivity(self, channel: MidiChannel) -> PitchBendSensitivity {
        if self.configuration.is_manager_channel(channel) {
            self.manager
        } else {
            self.member
        }
    }

    /// Returns which channels the zone uses.
    ///
    /// See [the type's example](Self#examples).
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

/// The one or two zones of an instrument: a Lower Zone, an Upper Zone or both.
///
/// Two zones let one instrument play two parts, such as the two hands of a keyboard. They never
/// share a channel. With two Manager Channels taken, 14 Member Channels are left to divide between
/// them.
///
/// There is no empty `Zones`. Use `Option<Zones>`, where `None` means MPE is off: the spec's MPE
/// Mode is on "when at least one MPE Zone is configured" (M1-100).
///
/// # Examples
///
/// A second zone is refused if it takes a channel the first one has:
///
/// ```
/// use tutti_mpe::zone::{Configuration, Error, Kind, MemberCount};
/// use tutti_mpe::{Zone, Zones};
///
/// let zone = |kind, count| Zone::from(Configuration::new(kind, MemberCount::new(count).unwrap()));
/// let zones = Zones::from_zone(zone(Kind::Lower, 7));
/// assert!(zones.with(zone(Kind::Upper, 7)).is_ok());
/// assert_eq!(zones.with(zone(Kind::Upper, 8)), Err(Error::Overlap));
/// assert!(zones.zone(Kind::Lower).is_some());
/// assert!(zones.zone(Kind::Upper).is_none());
/// ```
///
/// Two `Zones` with the same zones are equal, in whatever order they were added. With the `serde`
/// feature they are saved as a list of zones, checked when read back.
///
/// Specification: M1-100 section 2.2.1, "either one Zone or two Zones".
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
    /// Creates a set of one zone.
    ///
    /// See [the type's example](Self#examples).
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

    /// Returns the set with `zone` added, replacing the zone of the same kind.
    ///
    /// Use [`apply`](Self::apply) instead to handle an MPE Configuration Message, where the newer zone
    /// takes channels from the older one.
    ///
    /// # Errors
    ///
    /// Returns [`zone::Error::Overlap`] if `zone` uses a channel of the zone of the other kind. See
    /// [the type's example](Self#examples).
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

    /// Returns the zones a device has after it receives an MPE Configuration Message.
    ///
    /// `zones` is what it had before; `None` means no zone, which turns MPE Mode off.
    ///
    /// # How the newer message wins
    ///
    /// [`mcm::Message::Configure`] sets the zone of its kind, with the default pitch bend ranges. Any
    /// channels it takes are removed from the other zone, from the end that meets it. That zone keeps
    /// its bend ranges. If it has no Member Channel left, it is turned off.
    ///
    /// [`mcm::Message::Deactivate`] removes the zone of its kind.
    ///
    /// # Examples
    ///
    /// The Upper Zone shrinks to make room for a bigger Lower Zone, and then disappears:
    ///
    /// ```
    /// use tutti_mpe::Zones;
    /// use tutti_mpe::mcm::Message;
    /// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    ///
    /// let configure = |kind, count| {
    ///     Message::Configure(Configuration::new(kind, MemberCount::new(count).unwrap()))
    /// };
    /// let upper_count = |zones: Option<Zones>| {
    ///     Some(zones?.zone(Kind::Upper)?.configuration().member_count().get())
    /// };
    ///
    /// let zones = Zones::apply(None, configure(Kind::Upper, 7));
    /// let zones = Zones::apply(zones, configure(Kind::Lower, 10));
    /// assert_eq!(upper_count(zones), Some(4)); // 14 - 10
    /// let zones = Zones::apply(zones, configure(Kind::Lower, 15));
    /// assert_eq!(upper_count(zones), None);
    /// ```
    ///
    /// Specification: M1-100 sections 2.2.1 ("the most recent message shall take precedence (those
    /// MIDI Channels are reassigned to the newer Zone)" and "If this results in a Zone having no Member
    /// Channels, that Zone shall be deactivated") and 2.2.5.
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

    /// Returns the set without its zone of `kind`, or `None` if no zone is left.
    ///
    /// Removing a kind the set does not have changes nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// use tutti_mpe::Zones;
    ///
    /// let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// let zones = Zones::from_zone(lower.into());
    /// assert_eq!(zones.without(Kind::Upper), Some(zones));
    /// assert_eq!(zones.without(Kind::Lower), None);
    /// ```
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

    /// Returns the zone of `kind`, or `None` if the set has none.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn zone(&self, kind: Kind) -> Option<&Zone> {
        match kind {
            Kind::Lower => self.lower.as_ref(),
            Kind::Upper => self.upper.as_ref(),
        }
    }

    /// Returns the zones, the Lower Zone first.
    pub fn zones(&self) -> impl Iterator<Item = &Zone> + Clone {
        self.lower.iter().chain(self.upper.iter())
    }

    /// Returns the zone that uses `channel`, as Manager or Member, or `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::MidiChannel;
    /// use tutti_mpe::Zones;
    /// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    ///
    /// let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// let zones = Zones::from_zone(lower.into());
    /// assert!(zones.zone_of(MidiChannel::new(7).unwrap()).is_some()); // the last Member
    /// assert!(zones.zone_of(MidiChannel::new(8).unwrap()).is_none());
    /// ```
    #[must_use]
    pub fn zone_of(&self, channel: MidiChannel) -> Option<&Zone> {
        self.zones()
            .find(|zone| zone.configuration().contains(channel))
    }
}

impl<'a> IntoIterator for &'a Zones {
    type Item = &'a Zone;
    type IntoIter = core::iter::Flatten<core::array::IntoIter<Option<&'a Zone>, 2>>;

    /// The same zones as [`zones`](Zones::zones).
    fn into_iter(self) -> Self::IntoIter {
        [self.zone(Kind::Lower), self.zone(Kind::Upper)]
            .into_iter()
            .flatten()
    }
}

#[cfg(test)]
mod tests;
