//! The zone of the MIDI-CI MPE Profile (M2-120): a Manager Channel enabled anywhere, the channels
//! above it, and the zones of one Group.

use tutti_midi_ci::ProfileId;

use tutti_midi1::channel_mode::PitchBendSensitivity;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::channel_voice::BendValue;
use tutti_units::Semitones;

use crate::profile::level_one;
use crate::{ChannelResponse, MpeFeatures, MpeRouting, MpeZoneSpan, ProfileSpec};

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

    /// The zone's [`MpeRouting`]: which Channels are Manager and Member, and what the Profile asks
    /// for each message on each (M2-120 §4, Appendix E).
    #[must_use]
    pub const fn routing(&self) -> MpeRouting {
        MpeRouting::new(self.span, self.response)
    }

    /// The Pitch Bend in Hundred Cent Units that `value` is under the zone's range, the same for
    /// the Manager Channel and a Member Channel: `range * (value - 0x80000000) / 0x7FFFFFFF`,
    /// and no lower than `-range` (M2-120 Appendix C.3).
    #[must_use]
    pub fn bend_semitones(&self, value: BendValue) -> Semitones {
        let range = self.range.semitones().get();
        let offset = f64::from(value.get()) - f64::from(BendValue::CENTER.get());
        Semitones::new((range * offset / f64::from(i32::MAX)).max(-range))
    }

    /// The Pitch Bend a sender gives for a bend of `bend` Hundred Cent Units under the zone's
    /// range: `bend * 0x80000000 / range + 0x80000000`, rounded and no higher than `0xFFFFFFFF`
    /// (M2-120 Appendix C.1). A range of zero bends nowhere, so it is the centre.
    #[must_use]
    pub fn bend_value(&self, bend: Semitones) -> BendValue {
        let range = self.range.semitones().get();
        if range <= 0.0 {
            return BendValue::CENTER;
        }
        let half = f64::from(BendValue::CENTER.get());
        let raw = (bend.get() * half / range + half).round();
        // A negative or NaN `raw` is 0 and an overlarge one saturates the cast, so the word is
        // on `0..=u32::MAX` whatever the bend.
        BendValue::new(u32::try_from(raw as u64).unwrap_or(u32::MAX))
    }

    /// The Pitch Bend of a note, the sum of the Manager Channel's and its Member Channel's
    /// (M2-120 Appendix C.3, `pbTotal`).
    #[must_use]
    pub fn pitch_bend_total(&self, manager: BendValue, member: BendValue) -> Semitones {
        Semitones::new(self.bend_semitones(manager).get() + self.bend_semitones(member).get())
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
