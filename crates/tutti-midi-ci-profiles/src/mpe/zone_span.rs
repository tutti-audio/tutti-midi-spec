//! The channels of an MPE zone (M2-120 §2.1, §3.1; the layout both kinds of zone share).
//!
//! A Profile zone is enabled on a Manager Channel with a number of channels
//! (§3.1 steps 3 and 5): the Manager is the lowest and the Members are the
//! channels above it, so the zone ends by channel 16.

use crate::{ModeMessage, MpeChannels};
use tutti_midi1::MidiChannel;

/// The channels of one MPE Profile zone: the Manager Channel, which is the
/// lowest, and the Member Channels above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(
        try_from = "(MidiChannel, MpeChannels)",
        into = "(MidiChannel, MpeChannels)"
    )
)]
pub struct MpeZoneSpan {
    manager: MidiChannel,
    channels: MpeChannels,
}

/// A Manager Channel and a channel count whose zone runs past channel 16.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error(
    "a zone of {} channels from Channel {} runs past Channel 16",
    .channels.get(),
    .manager.get() + 1
)]
pub struct MpeZoneSpanError {
    /// The Manager Channel.
    pub manager: MidiChannel,
    /// The channel count.
    pub channels: MpeChannels,
}

impl TryFrom<(MidiChannel, MpeChannels)> for MpeZoneSpan {
    type Error = MpeZoneSpanError;

    /// The zone of `channels` channels from `manager` up.
    ///
    /// # Errors
    ///
    /// [`MpeZoneSpanError`] when it would run past channel 16.
    fn try_from((manager, channels): (MidiChannel, MpeChannels)) -> Result<Self, Self::Error> {
        Self::new(manager, channels).ok_or(MpeZoneSpanError { manager, channels })
    }
}

impl From<MpeZoneSpan> for (MidiChannel, MpeChannels) {
    fn from(span: MpeZoneSpan) -> Self {
        (span.manager, span.channels)
    }
}

impl MpeZoneSpan {
    /// The zone of `channels` channels from `manager` up, or `None` when it
    /// would run past channel 16.
    #[must_use]
    pub const fn new(manager: MidiChannel, channels: MpeChannels) -> Option<Self> {
        if manager.get() + channels.get() <= MidiChannel::MAX.get() + 1 {
            Some(Self { manager, channels })
        } else {
            None
        }
    }

    /// The Manager Channel.
    #[must_use]
    pub const fn manager(self) -> MidiChannel {
        self.manager
    }

    /// How many channels the zone has, the Manager Channel included.
    #[must_use]
    pub const fn channels(self) -> MpeChannels {
        self.channels
    }

    /// The Member Channels, in order.
    pub fn members(self) -> impl Iterator<Item = MidiChannel> + Clone {
        ((self.manager.get() + 1)..self.end()).filter_map(MidiChannel::new)
    }

    /// The Member Channel a sender gives a new note, given how many notes each Member Channel
    /// has active: the one with the fewest, the lowest on a tie. A note takes a Channel of its own
    /// while one is unoccupied, and shares one when none is (M2-120 §3.6.1, Appendix B).
    #[must_use]
    pub fn assign_member(self, active: impl Fn(MidiChannel) -> usize) -> MidiChannel {
        let first = MidiChannel::masked(self.manager.get() + 1);
        self.members()
            .skip(1)
            .fold((active(first), first), |best, channel| {
                let count = active(channel);
                if count < best.0 {
                    (count, channel)
                } else {
                    best
                }
            })
            .1
    }

    /// What a receiver does on every Channel of the zone when the Profile is enabled or
    /// disabled: the notes stop (as All Sound Off does) and the controls return to reasonable
    /// defaults (as Reset All Controllers does) (M2-120 §3.3). The Mode messages name the two
    /// effects; a receiver applies them itself and no message is sent.
    pub fn entry_reset(self) -> impl Iterator<Item = (MidiChannel, ModeMessage)> {
        (self.manager.get()..self.end())
            .map(MidiChannel::masked)
            .flat_map(|channel| {
                [ModeMessage::AllSoundOff, ModeMessage::ResetAllControllers]
                    .map(|effect| (channel, effect))
            })
    }

    /// Whether `channel` is the Manager or a Member.
    #[must_use]
    pub const fn contains(self, channel: MidiChannel) -> bool {
        channel.get() >= self.manager.get() && channel.get() < self.end()
    }

    /// Whether the two zones share a channel.
    #[must_use]
    pub const fn overlaps(self, other: Self) -> bool {
        self.manager.get() < other.end() && other.manager.get() < self.end()
    }

    /// The channel number above the zone's last, `16` for one that ends on
    /// channel 16.
    const fn end(self) -> u8 {
        self.manager.get() + self.channels.get()
    }
}
