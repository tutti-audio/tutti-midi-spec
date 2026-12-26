//! The latest value of each expression control on each Channel of a zone, kept whether or not a
//! note is playing (M2-120 sections 4.3 to 4.5).

use tutti_midi1::MidiChannel;
use tutti_ump::midi2;
use tutti_ump::midi2::{BendValue, ControlValue};
use tutti_units::Semitones;

use crate::mpe::{ExpressionController, Zone};

/// The latest value of each expression control one Channel received (M2-120 §4.3 to §4.5): `None` for one it has not
/// received.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ControlValues {
    /// Pitch Bend (§4.3).
    pub pitch_bend: Option<BendValue>,
    /// Channel Pressure, in its Control Change form (§4.4). A bipolar value is read as the form it
    /// replaces ([`ExpressionController::control_change_form`]).
    pub pressure: Option<ControlValue>,
    /// The Third Dimension of Control, in its Control Change 74 form (§4.5).
    pub third_dimension_of_control: Option<ControlValue>,
}

/// What a note on one Member Channel has: the values of the Manager Channel and of the Member
/// Channel, which a receiver combines for each Sounding Note (§4.2, Appendix D).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct NoteControls {
    /// The Manager Channel's latest values.
    pub manager: ControlValues,
    /// The Member Channel's latest values.
    pub member: ControlValues,
}

/// Remembers the latest Pitch Bend, Channel Pressure and Third Dimension of Control value on each
/// Channel of one zone, so that a new note can start from them. A value is kept from the message
/// that sets it, before any note, and stays after a Note Off: a new note on a Channel starts from
/// the latest values of the Manager Channel and its own Channel (§4.3 to §4.5).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::mpe::{ControlTracker, Zone};
/// use tutti_midi1::MidiChannel;
/// use tutti_mpe::zone::MemberCount;
/// use tutti_mpe::profile;
/// use tutti_ump::midi2::BendValue;
/// use tutti_ump::midi2::ChannelVoice;
///
/// let manager = MidiChannel::new(0).unwrap();
/// let member = MidiChannel::new(1).unwrap();
/// let span = profile::Zone::new(manager, MemberCount::new(3).unwrap()).unwrap();
/// let mut tracker = ControlTracker::new(Zone::new(span, Zone::DEFAULT_RANGE));
///
/// // A Pitch Bend received before any note is kept.
/// let bend = BendValue::new(0xC000_0000);
/// assert!(tracker.update(member, ChannelVoice::PitchBend(bend)));
/// let controls = tracker.note_controls(member).unwrap();
/// assert_eq!(controls.member.pitch_bend, Some(bend));
/// assert_eq!(controls.manager.pitch_bend, None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ControlTracker {
    zone: Zone,
    channels: [ControlValues; 16],
}

impl ControlTracker {
    /// Creates a tracker of `zone`'s Channels with no value received.
    ///
    /// # Examples
    ///
    /// See the example on [`ControlTracker`].
    #[must_use]
    pub const fn new(zone: Zone) -> Self {
        Self {
            zone,
            channels: [ControlValues {
                pitch_bend: None,
                pressure: None,
                third_dimension_of_control: None,
            }; 16],
        }
    }

    fn slot(&mut self, channel: MidiChannel) -> Option<&mut ControlValues> {
        self.zone
            .span()
            .contains(channel)
            .then(|| &mut self.channels[usize::from(channel.get())])
    }

    /// Stores `voice`, received on `channel`: a Pitch Bend, Channel Pressure or Control Change 74
    /// (or a bipolar Registered Controller of either) replaces the Channel's value, on the Manager
    /// Channel and on a Member Channel alike. Returns `true` if `voice` was one of them on a
    /// Channel of the zone, and `false` otherwise (nothing is stored).
    ///
    /// # Examples
    ///
    /// See the example on [`ControlTracker`].
    pub fn update(&mut self, channel: MidiChannel, voice: midi2::ChannelVoice) -> bool {
        let Some(values) = self.slot(channel) else {
            return false;
        };
        if let midi2::ChannelVoice::PitchBend(bend) = voice {
            values.pitch_bend = Some(bend);
            return true;
        }
        match ExpressionController::read(voice) {
            Some((ExpressionController::Pressure, value)) => values.pressure = Some(value),
            Some((ExpressionController::ThirdDimensionOfControl, value)) => {
                values.third_dimension_of_control = Some(value)
            }
            None => return false,
        }
        true
    }

    /// Returns the latest values of `channel`, or `None` for a Channel outside the zone.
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
    /// use tutti_midi_ci_profiles::mpe::{ControlTracker, ControlValues};
    ///
    /// let tracker = ControlTracker::new(zone);
    /// assert_eq!(tracker.values(MidiChannel::new(1).unwrap()), Some(ControlValues::default()));
    /// assert_eq!(tracker.values(MidiChannel::new(8).unwrap()), None);
    /// ```
    #[must_use]
    pub fn values(&self, channel: MidiChannel) -> Option<ControlValues> {
        self.zone
            .span()
            .contains(channel)
            .then(|| self.channels[usize::from(channel.get())])
    }

    /// Returns what a note starting on `member` has: the Manager Channel's and `member`'s latest values.
    /// `None` when `member` is not a Member Channel of the zone.
    ///
    /// # Examples
    ///
    /// See the example on [`ControlTracker`].
    #[must_use]
    pub fn note_controls(&self, member: MidiChannel) -> Option<NoteControls> {
        let span = self.zone.span();
        (member != span.manager_channel()).then_some(())?;
        Some(NoteControls {
            manager: self.values(span.manager_channel())?,
            member: self.values(member)?,
        })
    }

    /// Returns the Pitch Bend a note on `member` has, the sum of the Manager Channel's and the Member
    /// Channel's in [`Zone::range`] units, a Channel with no Pitch Bend yet counting as
    /// the centre (Appendix C.3). `None` when `member` is not a Member Channel of the zone.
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
    /// use tutti_midi_ci_profiles::mpe::ControlTracker;
    /// use tutti_units::Semitones;
    ///
    /// // With no Pitch Bend received, the note is not bent.
    /// let tracker = ControlTracker::new(zone);
    /// let total = tracker.pitch_bend_total(MidiChannel::new(1).unwrap());
    /// assert_eq!(total, Some(Semitones::new(0.0)));
    /// ```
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
