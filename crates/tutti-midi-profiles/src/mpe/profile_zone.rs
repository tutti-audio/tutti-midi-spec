//! The zone of the MIDI-CI MPE Profile (M2-120): a Manager Channel enabled anywhere, the channels
//! above it, and the zones of one Group.

use tutti_midi_ci::ProfileId;
use tutti_midi_mpe::PitchBendSensitivity;
use tutti_ump::{MidiChannel, U7};

use crate::profile::level_one;
use crate::{ChannelResponse, MpeFeatures, MpeZoneSpan, ProfileSpec};

/// One zone of the MIDI-CI MPE Profile (M2-120): a Manager Channel enabled
/// anywhere, the channels above it, the one bend range of the Manager and
/// every Member (section 3.5), and the Channel Response of its Members
/// (section 3.6), and the optional features its receiver declared (section 3.7,
/// [`MpeFeatures`], which a receiver that did not answer is taken to have the
/// default of). A MIDI-CI peer sets it through the Profile; it has no MPE
/// Configuration Message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ProfileZone {
    span: MpeZoneSpan,
    range: PitchBendSensitivity,
    response: ChannelResponse,
    #[cfg_attr(feature = "serde", serde(default))]
    features: MpeFeatures,
}

/// The Profile Number Bank (M2-120 Table 4).
const BANK: U7 = U7::new(0x31).unwrap();
/// The Profile Number.
const NUMBER: U7 = U7::new(0x00).unwrap();

impl ProfileSpec for ProfileZone {
    /// The Profile Id (M2-120 §3.2, Table 4): bank `0x31`, number `0x00`, version
    /// `0x01`, level `0x01`.
    const PROFILE: ProfileId = level_one(BANK, NUMBER);
}

impl ProfileZone {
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
    pub const fn with_response(mut self, response: ChannelResponse) -> Self {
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
    pub const fn with_features(mut self, features: MpeFeatures) -> Self {
        self.features = features;
        self
    }
}

#[cfg(test)]
mod tests;
