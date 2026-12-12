//! The MPE 1.1 zones of an instrument (M1-100): a zone with its bend ranges, the zones of one
//! Group, and whether MPE is in play.

use alloc::vec::Vec;
#[cfg(doc)]
use tutti_ump::Rpn;
use tutti_ump::{MidiChannel, MidiGroup, Ump};

use crate::{ChannelResponse, Mcm, MemberCount, MpeLayout, MpeZone, PitchBendSensitivity};

/// One MPE 1.1 zone (RP-053 / M1-100): a side, which fixes the master at
/// channel 1 or 16 and the way the members count, a bend range for the master
/// and one for the members, a member count and a response. It is what an MPE
/// Configuration Message declares ([`Mpe11Zones::configuration`], [`Mcm`]).
///
/// The MIDI-CI MPE Profile's zone (M2-120) has no Configuration Message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Mpe11Zone {
    side: MpeZone,
    member_count: MemberCount,
    master: PitchBendSensitivity,
    member: PitchBendSensitivity,
    response: ChannelResponse,
}

impl Mpe11Zone {
    /// A zone on `side` of `member_count` members, its master channel's bend
    /// range `master` and its members' `member`, with a polyphonic response.
    /// A receiver of an MPE Configuration Message resets the ranges to
    /// [`PitchBendSensitivity::MPE_MASTER_DEFAULT`] and
    /// [`PitchBendSensitivity::MPE_MEMBER_DEFAULT`].
    ///
    /// No zone describes a disabled one ([`Mcm::Disable`]).
    #[must_use]
    pub const fn new(
        side: MpeZone,
        member_count: MemberCount,
        master: PitchBendSensitivity,
        member: PitchBendSensitivity,
    ) -> Self {
        Self {
            side,
            member_count,
            master,
            member,
            response: ChannelResponse::Polyphonic,
        }
    }

    /// [`new`](Self::new) for the lower zone: master Ch1 (0), members from Ch2.
    #[must_use]
    pub const fn lower(
        member_count: MemberCount,
        master: PitchBendSensitivity,
        member: PitchBendSensitivity,
    ) -> Self {
        Self::new(MpeZone::Lower, member_count, master, member)
    }

    /// [`new`](Self::new) for the upper zone: master Ch16 (15), members from
    /// Ch15 counting down.
    #[must_use]
    pub const fn upper(
        member_count: MemberCount,
        master: PitchBendSensitivity,
        member: PitchBendSensitivity,
    ) -> Self {
        Self::new(MpeZone::Upper, member_count, master, member)
    }

    /// Which of the two zones this is, and hence which direction members count
    /// in.
    #[inline]
    #[must_use]
    pub const fn side(&self) -> MpeZone {
        self.side
    }

    /// The zone's master channel ([`MpeZone::master_channel`]).
    #[inline]
    #[must_use]
    pub const fn master_channel(&self) -> MidiChannel {
        self.side.master_channel()
    }

    /// How many member channels the zone claims.
    #[inline]
    #[must_use]
    pub const fn member_count(&self) -> MemberCount {
        self.member_count
    }

    /// The master channel's bend range, which applies to every note in the zone
    /// at once (RP-053 default 2 semitones).
    #[inline]
    #[must_use]
    pub const fn master_range(&self) -> PitchBendSensitivity {
        self.master
    }

    /// The members' bend range, which applies to a channel's single note
    /// (default 48; the master's 2 would bend a per-note gesture a 24th as
    /// far).
    #[inline]
    #[must_use]
    pub const fn member_range(&self) -> PitchBendSensitivity {
        self.member
    }

    /// The bend range that applies to `channel`: the master's on the master
    /// channel, the members' anywhere else.
    ///
    /// Use this rather than assuming a role's range: picking the wrong one is
    /// a silent 24x pitch error.
    #[inline]
    #[must_use]
    pub fn pitch_bend_range_for(&self, channel: MidiChannel) -> PitchBendSensitivity {
        if channel == self.master_channel() {
            self.master
        } else {
            self.member
        }
    }

    /// The mode the members start in: MPE 1.1's MIDI Mode 3 (polyphonic) or
    /// Mode 4 (M1-100 section 2.2.4.3). A Mono Mode On or Poly Mode On from
    /// the wire changes it.
    #[inline]
    #[must_use]
    pub const fn response(&self) -> ChannelResponse {
        self.response
    }

    /// The zone with `response` as the mode its members start in
    /// ([`response`](Self::response)).
    #[must_use]
    pub const fn channel_response(mut self, response: ChannelResponse) -> Self {
        self.response = response;
        self
    }

    /// The zone without the member channels `claimed` takes, or `None` when it keeps none
    /// (or loses its master): the members it keeps stay next to its master (M1-100
    /// section 2.2.1).
    fn without_channels_of(self, claimed: &MpeLayout) -> Option<Self> {
        if claimed.handles_channel(self.master_channel()) {
            return None;
        }
        let kept = self
            .layout()
            .member_channels()
            .filter(|&channel| !claimed.handles_channel(channel))
            .count();
        let member_count = MemberCount::new(u8::try_from(kept).ok()?)?;
        Some(Self {
            member_count,
            ..self
        })
    }

    /// Where the zone's channels sit: `1..=n` under the master at channel 0
    /// for the lower zone, `15-n..=14` under the master at channel 15 for the
    /// upper one.
    #[must_use]
    pub const fn layout(&self) -> MpeLayout {
        match self.side {
            // `MemberCount` holds at most 15, so the channels end by 16.
            MpeZone::Lower => {
                MpeLayout::unchecked(MidiChannel::MIN, MidiChannel::masked(1), self.member_count)
            }
            MpeZone::Upper => MpeLayout::unchecked(
                MidiChannel::MAX,
                MidiChannel::masked(15 - self.member_count.get()),
                self.member_count,
            ),
        }
    }
}

/// A list of zones that is not a zone layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum MpeZonesError {
    /// The list holds no zone.
    #[error("no MPE zone")]
    Empty,
    /// Two zones share a channel.
    #[error("MPE zones share a channel")]
    Overlap,
}

/// The MPE 1.1 zones of an instrument or of one Group: a lower zone, an upper
/// zone or both, sharing no channel.
///
/// Sixteen channels less two masters leave 14 members to share between the
/// lower zone's `1..=l` and the upper zone's `15-u..=14`. The zones are kept
/// by side, so equal sets compare equal whatever order their zones were added
/// in. There is no empty set: no zones is no `Mpe11Zones`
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
    type Error = MpeZonesError;

    fn try_from(zones: Vec<Mpe11Zone>) -> Result<Self, Self::Error> {
        let mut zones = zones.into_iter();
        let first = zones.next().ok_or(MpeZonesError::Empty)?;
        zones.try_fold(Self::single(first), |set, zone| {
            if set.on(zone.side()).is_some() {
                return Err(MpeZonesError::Overlap);
            }
            set.with(zone).ok_or(MpeZonesError::Overlap)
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

    /// The set with `zone` on its side, in place of the zone that was there,
    /// or `None` when it shares a channel with the zone on the other side.
    #[must_use]
    pub fn with(self, zone: Mpe11Zone) -> Option<Self> {
        let other = match zone.side() {
            MpeZone::Lower => self.upper,
            MpeZone::Upper => self.lower,
        };
        if other.is_some_and(|held| held.layout().span().overlaps(zone.layout().span())) {
            return None;
        }
        Some(match zone.side() {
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

    /// The zones a receiver holds after the MPE Configuration Message `mcm`, from the zones
    /// `zones` it held (M1-100 section 2.2.1): the newer message takes precedence.
    ///
    /// [`Mcm::Configure`] sets the zone of its side to that many Member Channels, with the
    /// default bend ranges ([`PitchBendSensitivity::MPE_MASTER_DEFAULT`],
    /// [`PitchBendSensitivity::MPE_MEMBER_DEFAULT`]) and a polyphonic response, and the
    /// channels it claims come off the other zone, from the end that meets it ("the most
    /// recent message shall take precedence (those MIDI Channels are reassigned to the newer
    /// Zone)"). A zone left with no Member Channels is deactivated ("If this results in a
    /// Zone having no Member Channels, that Zone shall be deactivated"), and one that keeps
    /// some keeps its ranges and response. [`Mcm::Disable`] takes its zone out. `None` when
    /// no zone is left, which deactivates MPE Mode.
    ///
    /// [`with`](Self::with) and the `TryFrom<Vec<Mpe11Zone>>` conversion refuse overlapping
    /// zones instead: a caller that builds zones directly states channels no message took.
    #[must_use]
    pub fn apply(zones: Option<Self>, mcm: Mcm) -> Option<Self> {
        match mcm {
            Mcm::Disable { zone } => zones?.without(zone),
            Mcm::Configure { zone, members } => {
                let newer = Mpe11Zone::new(
                    zone,
                    members,
                    PitchBendSensitivity::MPE_MASTER_DEFAULT,
                    PitchBendSensitivity::MPE_MEMBER_DEFAULT,
                );
                let older = zones
                    .and_then(|zones| zones.on(zone.other()).copied())
                    .and_then(|other| other.without_channels_of(&newer.layout()));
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

    /// The MPE Configuration Messages (M1-100 section 2.2.1) in `group` that take
    /// a receiver configured with the zones `had` to `want`: one with no Member
    /// Channels for each zone `had` has and `want` has not, then one for each
    /// zone `want` has with Member Channels `had` has not, the lower zone's
    /// first. A zone that goes is turned off before another one is configured,
    /// so a zone that takes its channels never overlaps it. A zone that stays as
    /// it is, whatever its ranges and response, is no message, since the
    /// message has neither.
    ///
    /// The message is a MIDI 2.0 Registered Controller (RPN), address
    /// [`Rpn::MPE_CONFIGURATION`], on the zone's *master* channel (Ch1 lower /
    /// Ch16 upper, which is how a receiver knows the zone): the data is the
    /// member count, in the top 7 bits of the 32-bit field (MSB-aligned, the
    /// spec's 7 to 32 convention) so it round-trips with
    /// [`Mcm::try_from`].
    pub fn configuration(
        had: Option<Self>,
        want: Option<Self>,
        group: MidiGroup,
    ) -> impl Iterator<Item = Ump> {
        Self::messages(group, move |side| {
            (
                Some(Self::members_on(had, side)),
                Self::members_on(want, side),
            )
        })
    }

    /// The MPE Configuration Messages in `group` that take a receiver whose
    /// configuration is not known to `want`: as
    /// [`configuration`](Self::configuration), with a message for each zone,
    /// one with no Member Channels for a zone `want` has not.
    pub fn full_configuration(want: Option<Self>, group: MidiGroup) -> impl Iterator<Item = Ump> {
        Self::messages(group, move |side| (None, Self::members_on(want, side)))
    }

    /// The messages that take each side from what `of` says it had (`None`:
    /// not known) to what it says it wants, the ones that turn a zone off
    /// first.
    fn messages(
        group: MidiGroup,
        of: impl Fn(MpeZone) -> (Option<Option<MemberCount>>, Option<MemberCount>),
    ) -> impl Iterator<Item = Ump> {
        let sides = [MpeZone::Lower, MpeZone::Upper];
        let mcms = sides.map(|side| {
            let (had, want) = of(side);
            Mcm::between(side, had, want)
        });
        let off = mcms
            .into_iter()
            .flatten()
            .filter(|m| matches!(m, Mcm::Disable { .. }));
        let on = mcms
            .into_iter()
            .flatten()
            .filter(|m| matches!(m, Mcm::Configure { .. }));
        off.chain(on).map(move |mcm| mcm.to_ump(group))
    }

    /// How many Member Channels the zone of `zones` on `side` has, if it has one.
    fn members_on(zones: Option<Self>, side: MpeZone) -> Option<MemberCount> {
        zones?.on(side).map(Mpe11Zone::member_count)
    }

    /// The set without its zone on `side`, or `None` when that was the only
    /// one. A side with no zone leaves the set as it is.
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

    /// The zone that owns `channel` (as its master or one of its members), if
    /// any. The zones share no channel, so there is at most one.
    #[must_use]
    pub fn zone_of(&self, channel: MidiChannel) -> Option<&Mpe11Zone> {
        self.zones().find(|z| z.layout().handles_channel(channel))
    }
}

/// How an instrument occupies the sixteen channels as a whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MpeMode {
    /// No MPE. Channels behave as ordinary MIDI 1.0 channels.
    #[default]
    Disabled,
    /// One or two MPE zones.
    Zones(Mpe11Zones),
    /// Single-channel **Note Number Rotation** (M2-104 Appendix C.3): all notes
    /// on the one channel, with no zones and no member-channel spreading.
    /// Rotation is a *sender* scheme and a receiver need not know it is used,
    /// so a receiver keeps the one channel's messages and ignores the rest.
    SingleChannelRotation {
        /// The one channel every note is sent on.
        channel: MidiChannel,
    },
}

#[cfg(test)]
mod tests;
