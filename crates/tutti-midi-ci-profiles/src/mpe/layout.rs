//! The MPE Profile's rules (M2-120) over its zone set, for `tutti_general_midi::mpe::Receiver`
//! and [`tutti_mpe::sender::Sender`].

use tutti_midi1::parameter_number::PitchBendSensitivity;
use tutti_midi1::{MidiChannel, control_change::ControllerNumber};
use tutti_mpe::{Layout, mcm};
use tutti_ump::midi2::ChannelVoice;

use crate::mpe::{
    ChannelResponse, Direction, ExpressionController, Message, PitchBendSupport, Requirement, Zone,
    ZoneSet,
};

/// Gives each zone of `zones` the bend range `range` answers for it.
fn set_ranges(zones: &mut ZoneSet<Zone>, range: impl Fn(Zone) -> PitchBendSensitivity) {
    let before = *zones;
    let mut ranged = before.zones().map(|zone| {
        Zone::new(zone.span(), range(zone))
            .with_response(zone.response())
            .with_features(zone.features())
    });
    // The same channels as before, so the set takes them.
    if let Some(first) = ranged.next()
        && let Ok(set) = ranged.try_fold(ZoneSet::single(first), ZoneSet::with)
    {
        *zones = set;
    }
}

/// The zones the Profile enabled, as a receiver applies them: give them to
/// `set_layout` of `tutti_general_midi::mpe::Receiver` each time a Profile is
/// enabled or disabled, and `None` when none is left. The bend range of a zone is the
/// receiver's: a zone that turns on starts at [`Zone::DEFAULT_RANGE`], the Manager Channel
/// changes it, and it stays while the zone does, whatever range the given [`Zone`] carries.
///
/// What a receiver takes on each Channel is Table 15 ([`MessagesUsed`](crate::mpe::MessagesUsed)):
/// what the Profile prohibits or advises against there is ignored, as are the notes, Polyphonic
/// Key Pressure and per-note messages it leaves undefined. A bipolar Registered Controller is
/// read as the Channel Pressure or Control Change 74 it replaces (section 4.8). The Profile has
/// no MPE Configuration Message and no mode message.
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_midi_ci_profiles::mpe::{Zone, ZoneSet};
/// use tutti_midi1::MidiChannel;
/// use tutti_mpe::profile;
/// use tutti_general_midi::mpe::Receiver;
/// use tutti_general_midi::receiver::{Config, InitializedMode, Modes};
/// use tutti_mpe::zone::MemberCount;
/// use tutti_midi1::receiver::PedalsAndModes;
/// use tutti_ump::Group;
/// use tutti_universal_sysex::tuning::Capacity;
/// use tutti_units::Semitones;
///
/// let manager = MidiChannel::new(0).unwrap();
/// let span = profile::Zone::new(manager, MemberCount::new(7).unwrap()).unwrap();
/// let notes = NonZeroUsize::new(16).unwrap();
/// let config = Config::new(notes, Semitones::new(48.0), Capacity::DEFAULT)
///     .with_modes(Modes::Own(InitializedMode::PLAIN, PedalsAndModes::Apply));
/// let mut receiver = Receiver::<u32, ZoneSet<Zone>>::new(Group::MIN, config);
/// receiver.set_layout(Some(ZoneSet::single(Zone::new(span, Zone::DEFAULT_RANGE))));
/// assert!(receiver.layout().is_some());
/// ```
impl Layout for ZoneSet<Zone> {
    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel> {
        self.zone_of(channel).map(|zone| zone.manager())
    }

    fn pitch_bend_sensitivity(&self, channel: MidiChannel) -> Option<PitchBendSensitivity> {
        self.zone_of(channel).map(|zone| zone.range())
    }

    /// The Manager Channel's is the one range of the zone (M2-120 section 3.5).
    fn set_pitch_bend_sensitivity(
        &mut self,
        channel: MidiChannel,
        sensitivity: PitchBendSensitivity,
    ) {
        let Some(manager) = self.manager_of(channel) else {
            return;
        };
        set_ranges(self, |zone| {
            if zone.manager() == manager {
                sensitivity
            } else {
                zone.range()
            }
        });
    }

    /// A zone that turns on starts at [`Zone::DEFAULT_RANGE`] (M2-120 section 3.5). One that
    /// stays, over the same Channels, keeps the range it has.
    fn take_over(&mut self, before: Option<&Self>) {
        set_ranges(self, |zone| {
            before
                .and_then(|before| before.zones().find(|old| old.span() == zone.span()))
                .map_or(Zone::DEFAULT_RANGE, |old| old.range())
        });
    }

    fn is_monophonic(&self, manager: MidiChannel) -> bool {
        self.zone_of(manager)
            .is_some_and(|zone| zone.response() == ChannelResponse::Monophonic)
    }

    fn mode_switch(&self, _channel: MidiChannel, _controller: ControllerNumber) -> Option<bool> {
        None
    }

    fn filter_received(
        &self,
        channel: MidiChannel,
        _monophonic: bool,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice> {
        let routing = self.zone_of(channel)?.messages_used();
        let message = Message::from(voice);
        let taken = match routing.requirement(routing.role(channel)?, Direction::Receive, message) {
            Requirement::Prohibited | Requirement::Discouraged => false,
            // The Profile says nothing of the messages it does not name; what it names and
            // leaves undefined, a receiver of it does not use.
            Requirement::Undefined => message == Message::Other,
            _ => true,
        };
        taken.then(|| ExpressionController::control_change_form(voice))
    }

    fn apply_configuration(_current: Option<Self>, _message: mcm::Message) -> Option<Option<Self>> {
        None
    }

    /// Nothing Table 15 ([`MessagesUsed`](crate::mpe::MessagesUsed)) prohibits a sender on the
    /// Channel is sent, and the Pitch Bend range so goes to the Manager Channel only (section
    /// 3.5). Pitch Bend, Channel Pressure and the third dimension take the forms the zone's
    /// receiver declared ([`Features`](crate::mpe::Features), section 3.7): the bipolar
    /// Registered Controller of [`ExpressionController`] when it supports that, never together
    /// with the Control Change form (section 4.9), the Control Change form when it supports only
    /// that, and nothing when it uses neither.
    fn filter_transmitted(
        &self,
        channel: MidiChannel,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice> {
        let zone = self.zone_of(channel)?;
        let routing = zone.messages_used();
        let message = Message::from(voice);
        let asked = routing.requirement(routing.role(channel)?, Direction::Transmit, message);
        if asked == Requirement::Prohibited {
            return None;
        }
        let features = zone.features();
        if matches!(voice, ChannelVoice::PitchBend(_)) {
            let used = features.pitch_bend == PitchBendSupport::PitchBendSupported;
            return used.then_some(voice);
        }
        let Some((control, value)) = ExpressionController::read(voice) else {
            return Some(voice);
        };
        let support = match control {
            ExpressionController::Pressure => features.channel_pressure,
            ExpressionController::ThirdDimensionOfControl => features.third_dimension_of_control,
        };
        control.receiver_message(support, value)
    }

    /// The bipolar Registered Controllers stand for Channel Pressure and Control Change 74
    /// (section 4.8).
    fn control_change_form(voice: ChannelVoice) -> ChannelVoice {
        ExpressionController::control_change_form(voice)
    }
}
