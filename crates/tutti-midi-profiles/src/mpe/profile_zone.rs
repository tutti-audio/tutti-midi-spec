//! The zone of the MIDI-CI MPE Profile (M2-120): a Manager Channel enabled anywhere, the channels
//! above it, and the zones of one Group.

use tutti_midi_ci::{ProfileId, StandardProfile};
use tutti_midi_mpe::PitchBendSensitivity;
use tutti_ump::{MidiChannel, U7};

use crate::{ChannelResponse, MpeFeatures, MpeZoneSet, MpeZoneSpan};

/// One zone of the MIDI-CI MPE Profile (M2-120): a Manager Channel enabled
/// anywhere, the channels above it, the one bend range of the Manager and
/// every Member (section 3.5), and the Channel Response of its Members
/// (section 3.6), and the optional features its receiver declared (section 3.7,
/// [`MpeFeatures`], which a receiver that did not answer is taken to have the
/// default of). A MIDI-CI peer sets it through the Profile; it has no MPE
/// Configuration Message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "ProfileZoneRaw", into = "ProfileZoneRaw")
)]
pub struct ProfileZone {
    span: MpeZoneSpan,
    range: PitchBendSensitivity,
    response: ChannelResponse,
    features: MpeFeatures,
}

/// The persisted shape of a [`ProfileZone`], checked by `TryFrom` on the way
/// back in.
#[cfg(feature = "serde")]
#[derive(serde::Serialize, serde::Deserialize)]
struct ProfileZoneRaw {
    manager: MidiChannel,
    channels: crate::MpeChannels,
    range: PitchBendSensitivity,
    response: ChannelResponse,
    #[serde(default)]
    features: MpeFeatures,
}

/// A manager and member count whose zone runs past channel 16, or has no member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a Profile zone has a manager, 1 or more members, and ends by channel 16")]
pub struct ProfileZoneError;

#[cfg(feature = "serde")]
impl From<ProfileZone> for ProfileZoneRaw {
    fn from(z: ProfileZone) -> Self {
        Self {
            manager: z.manager(),
            channels: z.span.channels(),
            range: z.range,
            response: z.response,
            features: z.features,
        }
    }
}

#[cfg(feature = "serde")]
impl TryFrom<ProfileZoneRaw> for ProfileZone {
    type Error = ProfileZoneError;

    fn try_from(raw: ProfileZoneRaw) -> Result<Self, Self::Error> {
        let span = MpeZoneSpan::new(raw.manager, raw.channels).ok_or(ProfileZoneError)?;
        Ok(Self::new(span, raw.range)
            .channel_response(raw.response)
            .mpe_features(raw.features))
    }
}

/// The Profile Number Bank (M2-120 Table 4).
const BANK: U7 = U7::new(0x31).unwrap();
/// The Profile Number.
const NUMBER: U7 = U7::new(0x00).unwrap();

impl ProfileZone {
    /// The Profile Id (M2-120 §3.2, Table 4): bank `0x31`, number `0x00`, version
    /// `0x01`, level `0x01`.
    pub const PROFILE: ProfileId = ProfileId::Standard(StandardProfile::new(
        BANK,
        NUMBER,
        crate::VERSION_ONE,
        crate::LEVEL_ONE,
    ));

    /// The bend range a Profile zone starts at, for its Manager and every Member: 48 semitones
    /// (M2-120 section 3.5).
    pub const DEFAULT_RANGE: PitchBendSensitivity =
        PitchBendSensitivity::from_semitones(U7::new(48).unwrap());

    /// A Profile zone over `span`'s channels (the Number of Channels of Set
    /// Profile On, appendix A.3), with `range` as the one bend range of the
    /// Manager and every Member (the Profile starts at
    /// [`ProfileZone::DEFAULT_RANGE`]), a polyphonic response,
    /// and the default [`MpeFeatures`]. Any channel can be a Manager.
    #[must_use]
    pub const fn new(span: MpeZoneSpan, range: PitchBendSensitivity) -> Self {
        Self {
            span,
            range,
            response: ChannelResponse::Polyphonic,
            features: MpeFeatures::DEFAULT,
        }
    }

    /// The channels the zone occupies.
    #[inline]
    #[must_use]
    pub const fn span(&self) -> MpeZoneSpan {
        self.span
    }

    /// The Manager Channel, the zone's lowest.
    #[inline]
    #[must_use]
    pub const fn manager(&self) -> MidiChannel {
        self.span.manager()
    }

    /// The one bend range of the Manager and every Member.
    #[inline]
    #[must_use]
    pub const fn range(&self) -> PitchBendSensitivity {
        self.range
    }

    /// How the members take notes (M2-120 section 3.6).
    #[inline]
    #[must_use]
    pub const fn response(&self) -> ChannelResponse {
        self.response
    }

    /// The zone with `response` as how its members take notes
    /// ([`response`](Self::response)).
    #[must_use]
    pub const fn channel_response(mut self, response: ChannelResponse) -> Self {
        self.response = response;
        self
    }

    /// The optional features the zone's receiver declared: how a sender may
    /// carry Pitch Bend, Channel Pressure and the Third Dimension of Control.
    #[inline]
    #[must_use]
    pub const fn features(&self) -> MpeFeatures {
        self.features
    }

    /// The zone with `features` as what its receiver declared
    /// ([`features`](Self::features)).
    #[must_use]
    pub const fn mpe_features(mut self, features: MpeFeatures) -> Self {
        self.features = features;
        self
    }
}

/// A list of Profile zones that is not a [`ProfileZones`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ProfileZonesError {
    /// The list holds no zone.
    #[error("no MPE Profile zone")]
    Empty,
    /// Two zones share a channel.
    #[error("MPE Profile zones share a channel")]
    Overlap,
}

/// The MIDI-CI MPE Profile zones of one Group: at least one, in order of
/// Manager Channel, no two sharing a channel (M2-120 section 3.4). A Manager
/// with at least one Member each fills the sixteen channels with at most
/// [`MAX`](Self::MAX) zones.
///
/// [`with`](Self::with) refuses a zone that shares a channel with one held.
/// The zones are kept in order of their Manager, so equal sets compare equal
/// whatever order their zones were added in. There is no empty set:
/// [`single`](Self::single) and [`with`](Self::with) build every set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "Vec<ProfileZone>", into = "Vec<ProfileZone>")
)]
pub struct ProfileZones {
    zones: [Option<ProfileZone>; Self::MAX],
}

impl From<ProfileZones> for Vec<ProfileZone> {
    fn from(zones: ProfileZones) -> Self {
        zones.zones().copied().collect()
    }
}

impl TryFrom<Vec<ProfileZone>> for ProfileZones {
    type Error = ProfileZonesError;

    fn try_from(zones: Vec<ProfileZone>) -> Result<Self, Self::Error> {
        let mut zones = zones.into_iter();
        let first = zones.next().ok_or(ProfileZonesError::Empty)?;
        zones
            .try_fold(Self::single(first), |set, zone| set.with(zone))
            .ok_or(ProfileZonesError::Overlap)
    }
}

impl ProfileZones {
    /// The most zones: eight, every zone with two channels at least.
    pub const MAX: usize = MpeZoneSet::MAX;

    /// The set of `zone` alone.
    #[must_use]
    pub const fn single(zone: ProfileZone) -> Self {
        let mut zones = [None; Self::MAX];
        zones[0] = Some(zone);
        Self { zones }
    }

    /// The set with `zone` added, or `None` when it shares a channel with one
    /// of the zones held.
    #[must_use]
    pub fn with(self, zone: ProfileZone) -> Option<Self> {
        if self.zones().any(|held| held.span().overlaps(zone.span())) {
            return None;
        }
        Some(Self::sorted(self.zones().copied().chain([zone])))
    }

    /// Builds the set of zones already known not to overlap, ordered by
    /// Manager.
    fn sorted(zones: impl Iterator<Item = ProfileZone>) -> Self {
        let mut held = [None; Self::MAX];
        let mut count = 0;
        for zone in zones {
            held[count] = Some(zone);
            count += 1;
        }
        held[..count].sort_by_key(|zone| zone.map(|z| z.manager().get()));
        Self { zones: held }
    }

    /// The zones, lowest Manager first.
    pub fn zones(&self) -> impl Iterator<Item = &ProfileZone> + Clone {
        self.zones.iter().flatten()
    }

    /// The zone that owns `channel` (as its Manager or one of its Members), if
    /// any. The zones share no channel, so there is at most one.
    #[must_use]
    pub fn zone_of(&self, channel: MidiChannel) -> Option<&ProfileZone> {
        self.zones().find(|z| z.span().contains(channel))
    }
}

#[cfg(test)]
mod tests;
