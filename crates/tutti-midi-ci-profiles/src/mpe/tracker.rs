//! The latest value of each MPE expression control on each Channel of a zone, kept whether or not
//! a note is playing (M2-120 §4.3, §4.4, §4.5).

use tutti_midi1::MidiChannel;
use tutti_ump::channel_voice::{BendValue, ControlValue};
use tutti_ump::midi2;
use tutti_units::Semitones;

use crate::{MpeExpression, ProfileZone};

/// The latest value of each expression control one Channel received: `None` for one it has not
/// received.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MpeControlValues {
    /// Pitch Bend (§4.3).
    pub pitch_bend: Option<BendValue>,
    /// Channel Pressure, in its Control Change form (§4.4). A bipolar value is read as the form it
    /// replaces ([`MpeExpression::control_change_form`]).
    pub pressure: Option<ControlValue>,
    /// The Third Dimension of Control, in its Control Change 74 form (§4.5).
    pub third_dimension: Option<ControlValue>,
}

/// What a note on one Member Channel has: the values of the Manager Channel and of the Member
/// Channel, which a receiver combines for each Sounding Note (§4.2, Appendix D).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MpeNoteControls {
    /// The Manager Channel's latest values.
    pub manager: MpeControlValues,
    /// The Member Channel's latest values.
    pub member: MpeControlValues,
}

/// The expression controls of every Channel of one zone. A value is kept from the message that
/// sets it, before any note, and stays after a Note Off: a new note on a Channel starts from the
/// latest values of the Manager Channel and its own Channel (§4.3 to §4.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpeControlTracker {
    zone: ProfileZone,
    channels: [MpeControlValues; 16],
}

impl MpeControlTracker {
    /// A tracker of `zone`'s Channels with no value received.
    #[must_use]
    pub const fn new(zone: ProfileZone) -> Self {
        Self {
            zone,
            channels: [MpeControlValues {
                pitch_bend: None,
                pressure: None,
                third_dimension: None,
            }; 16],
        }
    }

    fn slot(&mut self, channel: MidiChannel) -> Option<&mut MpeControlValues> {
        self.zone
            .span()
            .contains(channel)
            .then(|| &mut self.channels[usize::from(channel.get())])
    }

    /// Takes `voice` received on `channel`: a Pitch Bend, Channel Pressure or Control Change 74
    /// (or a bipolar Registered Controller of either) replaces the Channel's value, on the Manager
    /// Channel and on a Member Channel alike. Returns whether `voice` was one of them on a Channel
    /// of the zone.
    pub fn record(&mut self, channel: MidiChannel, voice: midi2::ChannelVoice) -> bool {
        let Some(values) = self.slot(channel) else {
            return false;
        };
        if let midi2::ChannelVoice::PitchBend(bend) = voice {
            values.pitch_bend = Some(bend);
            return true;
        }
        match MpeExpression::read(voice) {
            Some((MpeExpression::Pressure, value)) => values.pressure = Some(value),
            Some((MpeExpression::ThirdDimension, value)) => values.third_dimension = Some(value),
            None => return false,
        }
        true
    }

    /// The latest values of `channel`, or `None` for a Channel outside the zone.
    #[must_use]
    pub fn values(&self, channel: MidiChannel) -> Option<MpeControlValues> {
        self.zone
            .span()
            .contains(channel)
            .then(|| self.channels[usize::from(channel.get())])
    }

    /// What a note starting on `member` has: the Manager Channel's and `member`'s latest values.
    /// `None` when `member` is not a Member Channel of the zone.
    #[must_use]
    pub fn note_controls(&self, member: MidiChannel) -> Option<MpeNoteControls> {
        let span = self.zone.span();
        (member != span.manager()).then_some(())?;
        Some(MpeNoteControls {
            manager: self.values(span.manager())?,
            member: self.values(member)?,
        })
    }

    /// The Pitch Bend a note on `member` has, the sum of the Manager Channel's and the Member
    /// Channel's in [`ProfileZone::range`] units, a Channel with no Pitch Bend yet counting as
    /// the centre (Appendix C.3). `None` when `member` is not a Member Channel of the zone.
    #[must_use]
    pub fn pitch_bend_total(&self, member: MidiChannel) -> Option<Semitones> {
        let controls = self.note_controls(member)?;
        Some(self.zone.pitch_bend_total(
            controls.manager.pitch_bend.unwrap_or(BendValue::CENTER),
            controls.member.pitch_bend.unwrap_or(BendValue::CENTER),
        ))
    }
}

#[cfg(test)]
mod tests;
