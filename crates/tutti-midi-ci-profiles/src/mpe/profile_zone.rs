//! One zone of the MPE Profile: a Manager Channel and the Channels above it.

use tutti_midi_ci::profile_configuration::id;
use tutti_mpe::profile;

use tutti_midi1::parameter_number::PitchBendSensitivity;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::midi2::BendValue;
use tutti_units::{Real, Semitones};

use crate::common::Profile;
use crate::common::level_one;
use crate::mpe::{ChannelResponse, Features, MessagesUsed};

/// A zone of MPE Channels: a Manager Channel and the Member Channels above it, with one pitch
/// bend range, a [`ChannelResponse`] and the receiver's [`Features`] (M2-120 sections 3.5 to
/// 3.7).
///
/// Any Channel can be the Manager. A receiver that did not declare its features is taken to
/// have the default [`Features`]. A MIDI-CI peer sets the zone through the Profile; it has no
/// MPE Configuration Message.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::mpe::Zone;
/// use tutti_midi1::MidiChannel;
/// use tutti_mpe::zone::MemberCount;
/// use tutti_mpe::profile;
///
/// let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
/// let zone = Zone::new(span, Zone::DEFAULT_RANGE);
/// assert_eq!(zone.manager().get(), 0);
/// assert_eq!(zone.range(), Zone::DEFAULT_RANGE);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Zone {
    span: profile::Zone,
    range: PitchBendSensitivity,
    response: ChannelResponse,
    #[cfg_attr(feature = "serde", serde(default))]
    features: Features,
}

/// The Profile Number Bank (M2-120 Table 4).
const BANK: U7 = U7::new(0x31).unwrap();
/// The Profile Number.
const NUMBER: U7 = U7::new(0x00).unwrap();

impl Profile for Zone {
    /// The Profile Id (M2-120 §3.2, Table 4): bank `0x31`, number `0x00`, version
    /// `0x01`, level `0x01`.
    const PROFILE_ID: id::Id = level_one(BANK, NUMBER);
}

impl Zone {
    /// The bend range a Profile zone starts at, for its Manager and every Member: 48 semitones
    /// (M2-120 section 3.5).
    pub const DEFAULT_RANGE: PitchBendSensitivity =
        PitchBendSensitivity::from_semitones(U7::new(48).unwrap());

    /// Creates a zone over the Channels of `span` (the Number of Channels of Set Profile On,
    /// M2-120 Appendix A.3), with `range` as the one bend range of the Manager and every
    /// Member (the Profile starts at [`Zone::DEFAULT_RANGE`]), a polyphonic response and the
    /// default [`Features`]. Any Channel can be a Manager.
    ///
    /// # Examples
    ///
    /// See the example on [`Zone`].
    #[must_use]
    pub const fn new(span: profile::Zone, range: PitchBendSensitivity) -> Self {
        Self {
            span,
            range,
            response: ChannelResponse::Polyphonic,
            features: Features::DEFAULT,
        }
    }

    /// Returns the Channels the zone occupies.
    #[inline]
    #[must_use]
    pub const fn span(&self) -> profile::Zone {
        self.span
    }

    /// Returns the Manager Channel, the zone's lowest.
    #[inline]
    #[must_use]
    pub const fn manager(&self) -> MidiChannel {
        self.span.manager_channel()
    }

    /// Returns the one bend range of the Manager and every Member.
    #[inline]
    #[must_use]
    pub const fn range(&self) -> PitchBendSensitivity {
        self.range
    }

    /// Returns how the Member Channels take notes (M2-120 section 3.6).
    #[inline]
    #[must_use]
    pub const fn response(&self) -> ChannelResponse {
        self.response
    }

    /// The zone with `response` as how its members take notes
    /// ([`response`](Self::response)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_mpe::profile;
    /// # use tutti_mpe::zone::MemberCount;
    /// # let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
    /// # use tutti_midi_ci_profiles::mpe::Zone;
    /// # let zone = Zone::new(span, Zone::DEFAULT_RANGE);
    /// use tutti_midi_ci_profiles::mpe::ChannelResponse;
    ///
    /// let mono = zone.with_response(ChannelResponse::Monophonic);
    /// assert_eq!(mono.response(), ChannelResponse::Monophonic);
    /// ```
    #[must_use]
    pub const fn with_response(mut self, response: ChannelResponse) -> Self {
        self.response = response;
        self
    }

    /// The zone's [`MessagesUsed`]: which Channels are Manager and Member, and what the Profile
    /// asks for each message on each (M2-120 §4, Appendix E).
    #[must_use]
    pub const fn messages_used(&self) -> MessagesUsed {
        MessagesUsed::new(self.span, self.response)
    }

    /// Converts a Pitch Bend value to semitones using the zone's bend range. It is the same for
    /// the Manager Channel and a Member Channel: `range * (value - 0x80000000) / 0x7FFFFFFF`,
    /// and no lower than `-range` (M2-120 Appendix C.3).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_mpe::profile;
    /// # use tutti_mpe::zone::MemberCount;
    /// # let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
    /// # use tutti_midi_ci_profiles::mpe::Zone;
    /// # let zone = Zone::new(span, Zone::DEFAULT_RANGE);
    /// use tutti_ump::midi2::BendValue;
    /// use tutti_units::Semitones;
    ///
    /// assert_eq!(zone.bend_semitones(BendValue::CENTER), Semitones::new(0.0));
    /// ```
    #[must_use]
    pub fn bend_semitones(&self, value: BendValue) -> Semitones {
        let range = self.range.range().get();
        let offset = f64::from(value.get()) - f64::from(BendValue::CENTER.get());
        Semitones::new((range * offset / f64::from(i32::MAX)).max(-range))
    }

    /// Returns the Pitch Bend value a sender uses for a bend of `bend` semitones under the zone's
    /// range: `bend * 0x80000000 / range + 0x80000000`, rounded and no higher than `0xFFFFFFFF`
    /// (M2-120 Appendix C.1). A range of zero bends nowhere, so it is the centre.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_mpe::profile;
    /// # use tutti_mpe::zone::MemberCount;
    /// # let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
    /// # use tutti_midi_ci_profiles::mpe::Zone;
    /// # let zone = Zone::new(span, Zone::DEFAULT_RANGE);
    /// use tutti_ump::midi2::BendValue;
    /// use tutti_units::Semitones;
    ///
    /// assert_eq!(zone.bend_value(Semitones::new(0.0)), BendValue::CENTER);
    /// ```
    #[must_use]
    pub fn bend_value(&self, bend: Semitones) -> BendValue {
        let range = self.range.range().get();
        if range <= 0.0 {
            return BendValue::CENTER;
        }
        let half = f64::from(BendValue::CENTER.get());
        let raw = Real::round(bend.get() * half / range + half);
        // A negative or NaN `raw` is 0 and an overlarge one saturates the cast, so the word is
        // on `0..=u32::MAX` whatever the bend.
        BendValue::new(u32::try_from(raw as u64).unwrap_or(u32::MAX))
    }

    /// Returns the bend of a note: the Manager Channel's bend plus its Member Channel's, in
    /// semitones (`pbTotal`, M2-120 Appendix C.3).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_mpe::profile;
    /// # use tutti_mpe::zone::MemberCount;
    /// # let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
    /// # use tutti_midi_ci_profiles::mpe::Zone;
    /// # let zone = Zone::new(span, Zone::DEFAULT_RANGE);
    /// use tutti_ump::midi2::BendValue;
    /// use tutti_units::Semitones;
    ///
    /// let total = zone.pitch_bend_total(BendValue::CENTER, BendValue::CENTER);
    /// assert_eq!(total, Semitones::new(0.0));
    /// ```
    #[must_use]
    pub fn pitch_bend_total(&self, manager: BendValue, member: BendValue) -> Semitones {
        Semitones::new(self.bend_semitones(manager).get() + self.bend_semitones(member).get())
    }

    /// The optional features the zone's receiver declared: how a sender may
    /// carry Pitch Bend, Channel Pressure and the Third Dimension of Control.
    #[inline]
    #[must_use]
    pub const fn features(&self) -> Features {
        self.features
    }

    /// The zone with `features` as what its receiver declared
    /// ([`features`](Self::features)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_mpe::profile;
    /// # use tutti_mpe::zone::MemberCount;
    /// # let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
    /// # use tutti_midi_ci_profiles::mpe::Zone;
    /// # let zone = Zone::new(span, Zone::DEFAULT_RANGE);
    /// use tutti_midi_ci_profiles::mpe::{Features, PitchBendSupport};
    ///
    /// let features = Features {
    ///     pitch_bend: PitchBendSupport::NoSupport,
    ///     ..Features::default()
    /// };
    /// assert_eq!(zone.with_features(features).features(), features);
    /// ```
    #[must_use]
    pub const fn with_features(mut self, features: Features) -> Self {
        self.features = features;
        self
    }
}

#[cfg(test)]
mod tests;
