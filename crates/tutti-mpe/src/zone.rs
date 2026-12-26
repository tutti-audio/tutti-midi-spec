//! The channels an MPE zone uses: the Lower and Upper Zones of MPE 1.1.
//!
//! A *zone* is a block of MIDI channels that plays one instrument with a channel for each note. It
//! has a *Manager Channel*, for what concerns every note, and *Member Channels* for the notes
//! (M1-100 sections 1.5.1 and 2.2.1).

use core::ops::Range;

use tutti_midi1::MidiChannel;

mod member_count;

pub use member_count::MemberCount;

/// Which end of the 16 channels a zone starts from: the Lower Zone or the Upper Zone.
///
/// The Lower Zone is managed by the spec's Channel 1 and grows upward. The Upper Zone is managed by
/// Channel 16 and grows downward. An instrument split in two, such as a keyboard with a sound for
/// each hand, uses both (M1-100 sections 1.5.1 and 2.2.1).
///
/// [`MidiChannel`] counts from 0, as MIDI 2.0 packets do: the spec's Channel 1 is `0` and its
/// Channel 16 is `15`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Kind {
    /// The Lower Zone: Manager Channel 1, Member Channels counting up from Channel 2.
    Lower,
    /// The Upper Zone: Manager Channel 16, Member Channels counting down from Channel 15.
    Upper,
}

impl Kind {
    /// The other zone.
    pub(crate) const fn other(self) -> Self {
        match self {
            Self::Lower => Self::Upper,
            Self::Upper => Self::Lower,
        }
    }

    /// Returns the zone's Manager Channel: `0` for the Lower Zone, `15` for the Upper one.
    ///
    /// Messages for the whole zone arrive here, such as a pedal, and so does the zone's MPE
    /// Configuration Message.
    ///
    /// # Examples
    ///
    /// The two kinds are managed from opposite ends:
    ///
    /// ```
    /// use tutti_mpe::zone::Kind;
    ///
    /// assert_eq!(Kind::Lower.manager_channel().get(), 0); // the spec's Channel 1
    /// assert_eq!(Kind::Upper.manager_channel().get(), 15); // the spec's Channel 16
    /// ```
    #[inline]
    #[must_use]
    pub const fn manager_channel(self) -> MidiChannel {
        match self {
            Self::Lower => MidiChannel::MIN,
            Self::Upper => MidiChannel::MAX,
        }
    }
}

/// Which channels one zone uses: Lower or Upper, and how many Member Channels.
///
/// More Member Channels let more notes move independently at once. The Lower Zone's Member Channels
/// count up from the spec's Channel 2, and the Upper Zone's count down from Channel 15.
///
/// # Examples
///
/// A Lower Zone with room for 7 independent notes:
///
/// ```
/// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
///
/// let zone = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
/// // Channels count from 0: Channel 1 manages, Channels 2 to 8 take the notes.
/// assert_eq!(zone.manager_channel().get(), 0);
/// let members: Vec<u8> = zone.member_channels().map(|channel| channel.get()).collect();
/// assert_eq!(members, [1, 2, 3, 4, 5, 6, 7]);
/// assert_eq!(zone.kind(), Kind::Lower);
/// assert_eq!(zone.member_count().get(), 7);
/// assert!(zone.is_manager_channel(zone.manager_channel()));
/// assert!(!zone.is_member_channel(zone.manager_channel()));
/// assert!(zone.contains(zone.manager_channel()));
/// ```
///
/// # Two zones at once
///
/// Every kind and count is a valid configuration on its own. Two configurations can still
/// [overlap](Self::overlaps), even when one zone's Manager Channel is only a Member Channel of the
/// other.
///
/// Specification: M1-100 sections 2.2.1 and 2.2.3, "Zone configurations".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Configuration {
    kind: Kind,
    member_count: MemberCount,
}

impl Configuration {
    /// Creates the configuration of the `kind` zone with `member_count` Member Channels.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn new(kind: Kind, member_count: MemberCount) -> Self {
        Self { kind, member_count }
    }

    /// Returns whether this is the Lower or the Upper Zone.
    ///
    /// See [the type's example](Self#examples).
    #[inline]
    #[must_use]
    pub const fn kind(self) -> Kind {
        self.kind
    }

    /// Returns how many Member Channels the zone has.
    ///
    /// See [the type's example](Self#examples).
    #[inline]
    #[must_use]
    pub const fn member_count(self) -> MemberCount {
        self.member_count
    }

    /// Returns the zone's Manager Channel, where messages for the whole zone arrive.
    ///
    /// See [the type's example](Self#examples).
    #[inline]
    #[must_use]
    pub const fn manager_channel(self) -> MidiChannel {
        self.kind.manager_channel()
    }

    /// Returns the lowest numbered Member Channel.
    ///
    /// It is the first of [`member_channels`](Self::member_channels), and always exists. MPE gives
    /// it a job of its own: the messages that switch a zone to one note a channel are sent there
    /// (M1-100 section 2.2.4.3).
    ///
    /// # Examples
    ///
    /// The Upper Zone counts down, so its lowest Member Channel depends on the count:
    ///
    /// ```
    /// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    ///
    /// let upper = Configuration::new(Kind::Upper, MemberCount::new(3).unwrap());
    /// assert_eq!(upper.lowest_member_channel().get(), 12); // Members 12, 13, 14
    /// ```
    #[must_use]
    pub const fn lowest_member_channel(self) -> MidiChannel {
        MidiChannel::masked(self.member_numbers().start)
    }

    /// Returns the Member Channels, lowest first.
    pub fn member_channels(
        self,
    ) -> impl ExactSizeIterator<Item = MidiChannel> + DoubleEndedIterator + Clone {
        self.member_numbers().map(MidiChannel::masked)
    }

    /// Returns whether `channel` is the zone's Manager Channel.
    ///
    /// See [the type's example](Self#examples).
    #[inline]
    #[must_use]
    pub fn is_manager_channel(self, channel: MidiChannel) -> bool {
        channel == self.manager_channel()
    }

    /// Returns whether `channel` is one of the zone's Member Channels.
    ///
    /// The Manager Channel is not one.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn is_member_channel(self, channel: MidiChannel) -> bool {
        self.member_numbers().contains(&channel.get())
    }

    /// Returns whether the zone uses `channel`, as Manager or Member.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn contains(self, channel: MidiChannel) -> bool {
        self.is_manager_channel(channel) || self.is_member_channel(channel)
    }

    /// Returns whether the two zones use a channel in common.
    ///
    /// # Examples
    ///
    /// Two zones of 7 Member Channels fit side by side. Make one bigger and they collide:
    ///
    /// ```
    /// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    ///
    /// let zone = |kind, count| Configuration::new(kind, MemberCount::new(count).unwrap());
    /// assert!(!zone(Kind::Lower, 7).overlaps(zone(Kind::Upper, 7)));
    /// assert!(zone(Kind::Lower, 8).overlaps(zone(Kind::Upper, 7)));
    /// ```
    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        self.member_channels()
            .chain([self.manager_channel()])
            .any(|channel| other.contains(channel))
    }

    /// The Member Channel numbers: the one place the channel arithmetic is written.
    const fn member_numbers(self) -> Range<u8> {
        let count = self.member_count.get();
        match self.kind {
            Kind::Lower => 1..count + 1,
            Kind::Upper => MidiChannel::MAX.get() - count..MidiChannel::MAX.get(),
        }
    }
}

/// Why a list of zones cannot be made into [`Zones`](crate::Zones).
///
/// The spec's rule: "No MIDI Channel shall be assigned to more than one Zone" (M1-100 section
/// 2.2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The list is empty.
    #[error("no MPE zone")]
    Empty,
    /// Two zones use the same channel. Two zones of the same kind always do, because they share
    /// the Manager Channel.
    #[error("MPE zones share a channel")]
    Overlap,
}

#[cfg(test)]
mod tests;
